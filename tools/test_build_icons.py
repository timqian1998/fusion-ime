"""Geometry, file format and reproducibility checks for the icon builder."""

from base64 import b64decode
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import json
from math import pi
import os
import random
import shutil
import struct
import unittest
from unittest.mock import patch
from uuid import uuid4
from xml.etree import ElementTree
import zlib

from tools import build_icons as icons


def rectangle(left, top, right, bottom, reverse=False):
    points = [(left, top), (right, top), (right, bottom), (left, bottom)]
    if reverse:
        points.reverse()
    return [("M", *points[0]), *(("L", *point) for point in points[1:]), ("Z",)]


def unpack_png(png):
    """Read the emitted RGBA PNG and verify every chunk's checksum."""
    if png[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("invalid PNG signature")
    pos = 8
    chunks = {}
    while pos < len(png):
        length, kind = struct.unpack_from(">I4s", png, pos)
        data = png[pos + 8:pos + 8 + length]
        crc, = struct.unpack_from(">I", png, pos + 8 + length)
        if crc != zlib.crc32(kind + data):
            raise ValueError(f"invalid PNG CRC for {kind}")
        chunks[kind] = data
        pos += length + 12
    if list(chunks) != [b"IHDR", b"sRGB", b"IDAT", b"IEND"] or chunks[b"sRGB"] != b"\0":
        raise ValueError("invalid PNG chunks")
    width, height, depth, color, compression, filtering, interlace = struct.unpack(
        ">IIBBBBB", chunks[b"IHDR"]
    )
    if (depth, color, compression, filtering, interlace) != (8, 6, 0, 0, 0):
        raise ValueError("invalid PNG format")

    filtered = zlib.decompress(chunks[b"IDAT"])
    stride = width * 4
    if len(filtered) != height * (stride + 1):
        raise ValueError("invalid PNG scanline count")
    row = bytearray(stride)
    image = bytearray()
    for start in range(0, len(filtered), stride + 1):
        if filtered[start] != 2:
            raise ValueError("expected the Up filter")
        for column, difference in enumerate(filtered[start + 1:start + 1 + stride]):
            row[column] = (row[column] + difference) & 255
        image.extend(row)
    return width, height, bytes(image)


class RasterTest(unittest.TestCase):
    def test_square_coverage_on_full_and_fractional_pixels(self):
        u = icons.UNIT
        full_and_half = rectangle(u // 2, 0, 2 * u, 2 * u)
        self.assertEqual(icons.rasterize(3, 3, full_and_half),
                         bytes([8, 16, 0, 8, 16, 0, 0, 0, 0]))
        clipped = rectangle(-u, -u, u // 2, u // 2)
        self.assertEqual(icons.rasterize(2, 2, clipped), bytes([4, 0, 0, 0]))

    def test_circle_area_and_quadratic_curve(self):
        u = icons.UNIT
        circle = icons.rounded_box(4 * u, 4 * u, 60 * u, 60 * u, 28 * u)
        area = sum(icons.rasterize(64, 64, circle)) / icons.FULL_COVERAGE
        self.assertAlmostEqual(area, pi * 28**2, delta=8)

        # y = 4 * x * (1 - x) on the unit square; area under the arc is 2/3.
        side = 32 * u
        arch = [("M", 0, 0), ("Q", side // 2, 2 * side, side, 0), ("Z",)]
        area = sum(icons.rasterize(32, 32, arch)) / icons.FULL_COVERAGE
        self.assertAlmostEqual(area, 32**2 * 2 / 3, delta=3)

    def test_nonzero_fill_respects_contour_direction(self):
        u = icons.UNIT
        outer = rectangle(0, 0, 4 * u, 4 * u)
        hole = rectangle(u, u, 3 * u, 3 * u, reverse=True)
        solid = rectangle(u, u, 3 * u, 3 * u)
        self.assertEqual(icons.rasterize(4, 4, outer + hole),
                         bytes([16, 16, 16, 16, 16, 0, 0, 16, 16, 0, 0, 16, 16, 16, 16, 16]))
        self.assertEqual(icons.rasterize(4, 4, outer + solid), bytes([16] * 16))

    def test_premultiplied_coverage_to_straight_alpha(self):
        color = icons.pixels_for_coverage(False)
        self.assertEqual(color[0, 0], b"\0\0\0\0")
        self.assertEqual(color[8, 0], bytes((*icons.PURPLE, 128)))
        self.assertEqual(color[8, 4], bytes((169, 165, 219, 128)))
        template = icons.pixels_for_coverage(True)
        self.assertEqual(template[16, 8], bytes((0, 0, 0, 128)))


class AssetTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.outline_file = icons.ASSET_DIR / "glyph-rong.json"
        outlines = json.loads(cls.outline_file.read_text(encoding="utf-8"))["weights"]
        cls.files, cls.groups = icons.generate_assets(outlines)

    def test_deflate_boundary_lengths_and_literals(self):
        random_literals = random.Random(0).randbytes(1024)
        runs = b"".join(bytes([index + 1]) * length for index, length in enumerate(
            (1, 2, 3, 4, 10, 11, 18, 34, 66, 130, 226, 227, 257, 258, 259, 260, 511, 10000)
        ))
        for data in (b"", bytes(range(256)), random_literals, runs):
            with self.subTest(length=len(data)):
                self.assertEqual(zlib.decompress(icons.fixed_zlib(data)), data)

    def test_png_dimensions_pixels_and_template_channels(self):
        width, height, rgba = unpack_png(self.files["fusion-1024.png"])
        self.assertEqual((width, height), (1024, 1024))
        self.assertEqual(rgba[:4], b"\0\0\0\0")
        self.assertEqual(rgba[4 * 512:4 * 513], bytes((*icons.PURPLE, 255)))
        self.assertIn(b"\xff\xff\xff\xff", rgba)
        for name, size in [("fusion-template.png", 16), ("fusion-template@2x.png", 32)]:
            with self.subTest(name=name):
                width, height, rgba = unpack_png(self.files[name])
                self.assertEqual((width, height), (size, size))
                self.assertEqual(set(rgba[0::4] + rgba[1::4] + rgba[2::4]), {0})
                alpha = rgba[3::4]
                self.assertTrue({0, 255}.issubset(alpha))
                self.assertGreater(len(set(alpha)), 2)
                center_row = alpha[size * (size // 2):size * (size // 2 + 1)]
                inset = size // 8 + 1
                self.assertIn(0, center_row[inset:-inset])

    def test_ico_png_entries(self):
        ico = self.files["fusion.ico"]
        expected = (16, 20, 24, 32, 40, 48, 64, 256)
        self.assertEqual(struct.unpack_from("<HHH", ico), (0, 1, len(expected)))
        pos = 6 + 16 * len(expected)
        for index, size in enumerate(expected):
            with self.subTest(size=size):
                width, height, colors, reserved, planes, depth, length, offset = struct.unpack_from(
                    "<BBBBHHII", ico, 6 + index * 16
                )
                self.assertEqual((width, height, colors, reserved, planes, depth, offset),
                                 (size % 256, size % 256, 0, 0, 1, 32, pos))
                self.assertEqual(unpack_png(ico[offset:offset + length])[:2], (size, size))
                pos += length
        self.assertEqual(pos, len(ico))

    def test_icns_png_entries_and_retina_aliases(self):
        icns = self.files["fusion.icns"]
        expected = {
            b"icp4": 16, b"icp5": 32, b"icp6": 64, b"ic07": 128, b"ic08": 256,
            b"ic09": 512, b"ic10": 1024, b"ic11": 32, b"ic12": 64, b"ic13": 256, b"ic14": 512,
        }
        self.assertEqual(struct.unpack_from(">4sI", icns), (b"icns", len(icns)))
        pos = 8
        png_by_size = {}
        for _ in range(len(expected)):
            tag, length = struct.unpack_from(">4sI", icns, pos)
            size = expected.pop(tag)
            png = icns[pos + 8:pos + length]
            self.assertEqual(unpack_png(png)[:2], (size, size), tag)
            self.assertEqual(png, png_by_size.setdefault(size, png), tag)
            pos += length
        self.assertEqual(pos, len(icns))
        self.assertFalse(expected)

    def test_ios_icon_document_layers_and_glyph(self):
        document = json.loads(self.files["fusion.icon/icon.json"])
        self.assertEqual(document["fill"], {"solid": "srgb:0.32549,0.29020,0.71765,1.00000"})
        self.assertEqual(document["supported-platforms"], {"squares": "shared"})
        group, = document["groups"]
        layer, = group["layers"]
        self.assertTrue(layer["glass"])
        self.assertIn(f"fusion.icon/Assets/{layer['image-name']}", self.files)
        dark, = layer["fill-specializations"]
        self.assertEqual(dark, {"appearance": "dark",
                                "value": {"solid": "srgb:0.66275,0.63922,0.95294,1.00000"}})

        # The foreground is the universal icon's glyph alone, white on a
        # transparent full canvas, so iOS keeps the 60% glyph height.
        ns = {"svg": "http://www.w3.org/2000/svg"}
        layer_svg = ElementTree.fromstring(self.files["fusion.icon/Assets/rong.svg"])
        universal = ElementTree.fromstring(self.files["fusion.svg"])
        self.assertEqual(layer_svg.attrib["viewBox"], "0 0 1024 1024")
        path, = layer_svg.findall("./svg:path", ns)
        self.assertEqual(path.attrib["fill"], "#fff")
        self.assertEqual(path.attrib["d"], universal.findall("./svg:path", ns)[1].attrib["d"])

    def test_preview_has_every_size_on_four_backgrounds_at_both_scales(self):
        preview = ElementTree.fromstring(icons.preview_svg(self.groups))
        ns = {"svg": "http://www.w3.org/2000/svg"}
        definitions = preview.findall("./svg:defs/svg:image", ns)
        images = [png for group in self.groups.values() for png in group.values()]
        self.assertEqual(len(definitions), len(images))
        uses = preview.findall("./svg:use", ns)
        self.assertEqual(len(uses), 8 * len(images))
        for definition, image in zip(definitions, images):
            self.assertEqual(b64decode(definition.attrib["href"].split(",", 1)[1]), image)
            references = [node for node in uses if node.attrib["href"] == "#" + definition.attrib["id"]]
            for zoom in (1, 2):
                self.assertEqual(sum(node.attrib["transform"].endswith(f" scale({zoom})")
                                     for node in references), 4)

    def test_regeneration_is_identical_and_check_flags_stale_and_missing(self):
        directory = icons.ROOT / f"tmp-icons-{uuid4().hex}"
        directory.mkdir()
        self.addCleanup(shutil.rmtree, directory)
        cache = directory / "cache"
        preview = cache / "screenshots/t50/preview.svg"
        shutil.copyfile(self.outline_file, directory / "glyph-rong.json")
        with patch.dict(os.environ, {"FUSION_IME_HOME": str(cache)}), redirect_stdout(StringIO()):
            self.assertEqual(icons.main([], asset_dir=directory), 0)
            for name, data in self.files.items():
                self.assertEqual((directory / name).read_bytes(), data, name)
            self.assertEqual(preview.read_bytes(), icons.preview_svg(self.groups))
            preview.unlink()
            self.assertEqual(icons.main(["--check"], asset_dir=directory), 0)
            stale = directory / "fusion.svg"
            stale.write_bytes(b"old")
            (directory / "fusion.ico").unlink()
            with redirect_stderr(StringIO()) as diagnostics:
                self.assertEqual(icons.main(["--check"], asset_dir=directory), 1)
            self.assertIn("fusion.svg, fusion.ico missing or stale", diagnostics.getvalue())
            self.assertEqual(stale.read_bytes(), b"old")
            self.assertFalse((directory / "fusion.ico").exists())
            self.assertFalse(preview.exists())


if __name__ == "__main__":
    unittest.main()
