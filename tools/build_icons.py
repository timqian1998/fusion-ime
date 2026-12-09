"""Build the Fusion artwork from the checked-in outline with Python's standard library."""

import argparse
from base64 import b64encode
from itertools import pairwise
import json
from pathlib import Path
import re
import struct
import sys
import zlib

if __package__:
    from .data.storage import ROOT, atomic_open, cache_home
else:
    from data.storage import ROOT, atomic_open, cache_home


ASSET_DIR = ROOT / "assets/icon"
WINDOWS_SIZES = (16, 20, 24, 32, 40, 48, 64, 256)
MAC_ENTRIES = (
    (b"icp4", 16), (b"ic11", 32), (b"icp5", 32), (b"ic12", 64),
    (b"icp6", 64), (b"ic07", 128), (b"ic13", 256), (b"ic08", 256),
    (b"ic14", 512), (b"ic09", 512), (b"ic10", 1024),
)
TEMPLATE_SIZES = (16, 32)
PURPLE = (83, 74, 183)
# iOS dark appearance: the system supplies a dark background and the glyph
# keeps the brand hue, lightened so it reads on black.
DARK_GLYPH = (169, 163, 243)
IOS_ICON = "fusion.icon"
UNIT = 1024  # Fixed-point units per output pixel.
SAMPLES = 4
STEP = UNIT // SAMPLES
HALF_STEP = STEP // 2
FULL_COVERAGE = SAMPLES**2


def round_div(numerator, denominator):
    return (numerator + denominator // 2) // denominator


def ceil_div(numerator, denominator):
    return -(-numerator // denominator)


def flatten(points):
    """Subdivide a quadratic or cubic until its second differences are small."""
    for (ax, ay), (bx, by), (cx, cy) in zip(points, points[1:], points[2:]):
        if max(abs(ax - 2 * bx + cx), abs(ay - 2 * by + cy)) > UNIT // 16:
            left = [points[0]]
            right = [points[-1]]
            while len(points) > 1:
                points = [((ax + bx) // 2, (ay + by) // 2)
                          for (ax, ay), (bx, by) in pairwise(points)]
                left.append(points[0])
                right.append(points[-1])
            yield from flatten(left)
            yield from flatten(right[::-1])
            return
    yield points[-1]


def edges(commands):
    for verb, *coordinates in commands:
        points = list(zip(coordinates[::2], coordinates[1::2]))
        match verb:
            case "M":
                current = start = points[0]
                continue
            case "L":
                targets = points
            case "Q" | "C":
                targets = flatten([current, *points])
            case "Z":
                targets = [start]
            case _:
                raise ValueError(f"unknown path operator: {verb}")
        for target in targets:
            yield current, target
            current = target


def rasterize(width, height, commands):
    """Return one 0–16 coverage value per pixel using nonzero winding."""
    scanlines = [[] for _ in range(height * SAMPLES)]
    for (ax, ay), (bx, by) in edges(commands):
        if ay == by:
            continue
        winding = 1 if ay < by else -1
        if ay > by:
            ax, bx, ay, by = bx, ax, by, ay
        first = max(0, ceil_div(ay - HALF_STEP, STEP))
        last = min(len(scanlines), ceil_div(by - HALF_STEP, STEP))
        dy = by - ay
        dx = bx - ax
        for row in range(first, last):
            y = row * STEP + HALF_STEP
            # Locate the first sample center on or to the right of the crossing.
            crossing = ceil_div((ax - HALF_STEP) * dy + (y - ay) * dx, STEP * dy)
            scanlines[row].append((crossing, winding))

    covered = bytearray()
    for offset in range(0, len(scanlines), SAMPLES):
        parts = [0] * width
        full = [0] * (width + 1)
        for crossings in scanlines[offset:offset + SAMPLES]:
            winding = left = 0
            for right, delta in sorted(crossings):
                if winding:
                    add_span(parts, full, max(0, left), min(width * SAMPLES, right))
                left = right
                winding += delta
        count = 0
        for full_delta, part in zip(full, parts):
            count += full_delta
            covered.append(count + part)
    return covered


def add_span(parts, full, left, right):
    if left >= right:
        return
    first, start = divmod(left, SAMPLES)
    last, stop = divmod(right, SAMPLES)
    if first == last:
        parts[first] += stop - start
    else:
        parts[first] += SAMPLES - start
        if stop:
            parts[last] += stop
        full[first + 1] += SAMPLES
        full[last] -= SAMPLES


def rounded_box(left, top, right, bottom, radius, continuous=False):
    """Return a rectangle with cubic circular or curvature-continuous corners."""
    r = radius
    if continuous:
        # Both straight joins have zero curvature. The mirrored halves meet
        # along the diagonal with matching tangent and curvature.
        join = round_div(235 * r, 1000)
        tangent = round_div(28 * r, 100)
        corner = [
            (tangent, 0, r - 2 * join, 0, r - join, join),
            (r, 2 * join, r, r - tangent, r, r),
        ]
    else:
        tangent = round_div(5523 * r, 10000)
        corner = [(tangent, 0, r, r - tangent, r, r)]

    yield "M", left + r, top
    # Local top-right corner rotated clockwise into each of the four positions.
    corners = (
        (right - r, top, 1, 0), (right, bottom - r, 0, 1),
        (left + r, bottom, -1, 0), (left, top + r, 0, -1),
    )
    for x, y, cos, sin in corners:
        yield "L", x, y
        for controls in corner:
            points = ((x + cos * u - sin * v, y + sin * u + cos * v)
                      for u, v in zip(controls[::2], controls[1::2]))
            yield ("C", *(value for point in points for value in point))
    yield ("Z",)


def place_glyph(glyph, center_x, center_y, height):
    left, bottom, right, top = glyph["bounds"]
    font_height = top - bottom
    for contour in glyph["contours"]:
        for op, *coords in contour["commands"]:
            placed = []
            for x, y in zip(coords[::2], coords[1::2]):
                px = center_x + round_div((2 * x - left - right) * height, 2 * font_height)
                py = center_y + round_div((top + bottom - 2 * y) * height, 2 * font_height)
                placed.extend((px, py))
            yield (op, *placed)


def artwork(outlines, style, size):
    """Return the two paths in canvas coordinates."""
    canvas = size * UNIT
    tile_height = tile_width = canvas
    if style == "mac":
        tile_height = tile_width = size * 824
        radius = size * 185
    elif style == "template":
        tile_width = canvas * 7 // 8
        tile_height = canvas * 3 // 4
        radius = canvas * 5 // 32
    else:
        if style == "windows" and size >= 32:
            tile_height = tile_width = canvas - 2 * round_div(canvas, 32)
        radius = round_div(tile_width, 5)
    center = canvas // 2
    box = rounded_box(center - tile_width // 2, center - tile_height // 2,
                      center + tile_width // 2, center + tile_height // 2,
                      radius, continuous=style == "mac")

    height = round_div(tile_height * 3, 5)
    shift_x = shift_y = 0
    if style == "windows" and size in (16, 20, 24):
        height = {16: 12, 20: 14, 24: 14}[size] * UNIT
        shift_x = UNIT // 4 if size == 16 else 0
        shift_y = UNIT // 4
    if style == "mac" and size == 16:
        height = 10 * UNIT
        shift_y = UNIT // 4
    if style == "template":
        height = (9 if size == 16 else 16) * UNIT
        shift_y = UNIT // 4 if size == 16 else 0
    weight = "heavy" if size <= 24 else "bold"
    glyph = place_glyph(outlines[weight], center + shift_x, center + shift_y, height)
    return box, glyph


def pixels_for_coverage(template):
    table = {}
    for background in range(FULL_COVERAGE + 1):
        for glyph in range(background + 1):
            fill = background - glyph
            if template:
                table[background, glyph] = bytes((0, 0, 0, round_div(fill * 255, FULL_COVERAGE)))
            else:
                # Every glyph sample sits inside the tile. Sum premultiplied
                # sRGB samples, then unpremultiply for PNG's straight alpha.
                rgb = [round_div(fill * channel + glyph * 255, background)
                       if background else 0 for channel in PURPLE]
                table[background, glyph] = bytes((*rgb, round_div(background * 255, FULL_COVERAGE)))
    return table


def render_icon(outlines, style, size):
    box, glyph = artwork(outlines, style, size)
    base = rasterize(size, size, box)
    lettering = rasterize(size, size, glyph)
    pixels = pixels_for_coverage(style == "template")
    return b"".join(pixels[pair] for pair in zip(base, lettering))


def fixed_code(symbol):
    if symbol < 144:
        code, bits = 48 + symbol, 8
    elif symbol < 256:
        code, bits = 400 + symbol - 144, 9
    elif symbol < 280:
        code, bits = symbol - 256, 7
    else:
        code, bits = 192 + symbol - 280, 8
    return int(f"{code:0{bits}b}"[::-1], 2), bits


FIXED_CODES = tuple(map(fixed_code, range(288)))
# RFC 1951 section 3.2.5: lengths sorted by their fixed-Huffman symbol.
LENGTH_BASES = (3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27,
                31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258)
SAME_BYTE = re.compile(rb"(.)\1{3,}", flags=re.DOTALL)


def fixed_zlib(data):
    """Encode one fixed-Huffman DEFLATE block with distance-one runs.

    Explicit codes keep output stable across the zlib versions bundled by
    different Python builds. zlib computes the stream and PNG checksums.
    """
    output = bytearray(b"\x78\x01")
    pending = 0b011  # Final block, fixed codes, in DEFLATE's low-bit-first order.
    count = 3

    def write(bits, length):
        nonlocal pending, count
        pending |= bits << count
        count += length
        while count >= 8:
            output.append(pending & 255)
            pending >>= 8
            count -= 8

    def literal(value):
        write(*FIXED_CODES[value])

    end = 0
    for run in SAME_BYTE.finditer(data):
        start = run.start()
        for value in data[end:start + 1]:
            literal(value)
        end = run.end()
        remaining = end - start - 1
        while remaining >= 3:
            length = min(remaining, 258)
            index = next(i for i in range(len(LENGTH_BASES) - 1, -1, -1)
                         if LENGTH_BASES[i] <= length)
            literal(257 + index)
            extra = max(0, index // 4 - 1) if length < 258 else 0
            write(length - LENGTH_BASES[index], extra)
            write(0, 5)  # Distance code zero copies the last byte.
            remaining -= length
        for _ in range(remaining):
            literal(data[start])
    for value in data[end:]:
        literal(value)
    literal(256)
    if count:
        output.append(pending)
    output.extend(struct.pack(">I", zlib.adler32(data)))
    return bytes(output)


def png_chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def encode_png(width, height, rgba):
    stride = width * 4
    previous = bytes(stride)
    filtered = bytearray()
    for start in range(0, height * stride, stride):
        row = rgba[start:start + stride]
        filtered.append(2)  # Up filter preserves runs in flat-color artwork.
        filtered.extend(bytes(stride) if row == previous else
                        bytes((value - above) & 255 for value, above in zip(row, previous)))
        previous = row
    return b"\x89PNG\r\n\x1a\n" + b"".join((
        png_chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)),
        png_chunk(b"sRGB", b"\x00"),
        png_chunk(b"IDAT", fixed_zlib(filtered)),
        png_chunk(b"IEND", b""),
    ))


def encode_ico(images):
    offset = 6 + 16 * len(images)
    directory = bytearray(struct.pack("<HHH", 0, 1, len(images)))
    for size, png in images.items():
        directory.extend(struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(png), offset))
        offset += len(png)
    return bytes(directory) + b"".join(images.values())


def encode_icns(images):
    blocks = []
    for kind, size in MAC_ENTRIES:
        png = images[size]
        blocks.append(struct.pack(">4sI", kind, len(png) + 8) + png)
    body = b"".join(blocks)
    return struct.pack(">4sI", b"icns", len(body) + 8) + body


def svg_path(commands):
    def decimal(value):
        # UNIT = 2**10, so each coordinate has an exact decimal expansion.
        return f"{value / UNIT:.10f}".rstrip("0").rstrip(".")

    return " ".join(" ".join([op, *map(decimal, coords)]) for op, *coords in commands)


def encode_svg(outlines):
    box, glyph = artwork(outlines, "universal", 1024)
    color = "#" + bytes(PURPLE).hex()
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" role="img">\n'
        '  <title>融合输入法</title>\n'
        f'  <path fill="{color}" d="{svg_path(box)}"/>\n'
        f'  <path fill="#fff" fill-rule="nonzero" d="{svg_path(glyph)}"/>\n'
        '</svg>\n'
    ).encode("utf-8")


def srgb(color):
    return "srgb:" + ",".join(f"{channel / 255:.5f}" for channel in (*color, 255))


def encode_glyph_svg(outlines):
    """The white glyph alone on the 1024 canvas: the iOS icon's foreground layer."""
    _, glyph = artwork(outlines, "universal", 1024)
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">\n'
        f'  <path fill="#fff" fill-rule="nonzero" d="{svg_path(glyph)}"/>\n'
        '</svg>\n'
    ).encode("utf-8")


def encode_icon_document():
    """Icon Composer document for iOS: a purple background and one glass glyph layer.

    The system masks the square and renders the clear and tinted appearances
    from the layers. actool flattens the same document for iOS 17 and 18.
    """
    document = {
        "fill": {"solid": srgb(PURPLE)},
        "groups": [{
            "layers": [{
                "fill-specializations": [{"appearance": "dark", "value": {"solid": srgb(DARK_GLYPH)}}],
                "glass": True,
                "image-name": "rong.svg",
                "name": "rong",
            }],
            "shadow": {"kind": "neutral", "opacity": 0.5},
            "translucency": {"enabled": True, "value": 0.5},
        }],
        "supported-platforms": {"squares": "shared"},
    }
    return (json.dumps(document, indent=2, sort_keys=True) + "\n").encode("utf-8")


def generate_assets(outlines):
    def png(style, size):
        return encode_png(size, size, render_icon(outlines, style, size))

    windows = {size: png("windows", size) for size in WINDOWS_SIZES}
    mac = {size: png("mac", size) for size in dict.fromkeys(size for _, size in MAC_ENTRIES)}
    template = {size: png("template", size) for size in TEMPLATE_SIZES}
    universal = {1024: png("universal", 1024)}
    files = {
        "fusion.svg": encode_svg(outlines),
        "fusion-1024.png": universal[1024],
        "fusion.ico": encode_ico(windows),
        "fusion.icns": encode_icns(mac),
        "fusion-template.png": template[16],
        "fusion-template@2x.png": template[32],
        f"{IOS_ICON}/icon.json": encode_icon_document(),
        f"{IOS_ICON}/Assets/rong.svg": encode_glyph_svg(outlines),
    }
    return files, {"Windows ICO": windows, "macOS ICNS": mac,
                   "macOS input source": template, "Universal PNG": universal}


PREVIEW_BACKGROUNDS = (
    ("Light", "#f6f7fa", "#253149"), ("Dark", "#24272f", "#e5e9f0"),
    ("Windows taskbar", "#212a3a", "#edf1f6"), ("macOS menu bar", "#e5e7eb", "#223049"),
)


def preview_svg(groups):
    """One scrollable image. Each embedded source PNG is reused at exact scales."""
    definitions = []
    content = []
    page_width = 0
    y = 28

    def text(x, baseline, label, color="#253149", font_size=14):
        content.append(f'<text x="{x}" y="{baseline}" fill="{color}" font-size="{font_size}">{label}</text>')

    def panel(x, y, width, height, tiles, zoom, name, background, ink):
        content.append(f'<rect x="{x}" y="{y}" width="{width}" height="{height}" fill="{background}"/>')
        text(x + 12, y + 22, f"{name} · {zoom * 100}%", ink)
        offset = x + 12
        for size, image_id in tiles:
            side = size * zoom
            cell = max(44, side + 12)
            left = offset + (cell - side) // 2
            top = y + 36 + (height - 60 - side) // 2
            content.append(f'<use href="#{image_id}" transform="translate({left} {top}) scale({zoom})"/>')
            text(left + side // 2 - 12, y + height - 8, f"{size} px", ink, 11)
            offset += cell

    def row(tiles, zoom):
        nonlocal y, page_width
        largest = max(size for size, _ in tiles) * zoom
        width = max(190, sum(max(44, size * zoom + 12) for size, _ in tiles) + 24)
        height = largest + 60
        columns = 4 if width <= 280 else 2
        page_width = max(page_width, columns * (width + 12) + 12)
        for index, background in enumerate(PREVIEW_BACKGROUNDS):
            x = 12 + (index % columns) * (width + 12)
            top = y + (index // columns) * (height + 8)
            panel(x, top, width, height, tiles, zoom, *background)
        y += (4 // columns) * (height + 8)

    sections = []
    for group_index, (label, images) in enumerate(groups.items()):
        small, large = [], []
        for size, png in images.items():
            image_id = f"icon-{group_index}-{size}"
            data = b64encode(png).decode("ascii")
            definitions.append(
                f'<image id="{image_id}" width="{size}" height="{size}" '
                f'style="image-rendering:pixelated" href="data:image/png;base64,{data}"/>'
            )
            (small if size <= 64 else large).append((size, image_id))
        sections.append((label, small, large))

    for index, title in ((1, "16–64 px"), (2, "128–1024 px")):
        text(12, y, title, font_size=21)
        y += 30
        for section in sections:
            label, tiles = section[0], section[index]
            if not tiles:
                continue
            text(12, y, label, font_size=17)
            y += 10
            batches = (tiles,) if index == 1 else tuple([tile] for tile in tiles)
            for batch in batches:
                for zoom in (1, 2):
                    row(batch, zoom)
            y += 22
    return "\n".join([
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{page_width}" height="{y}" font-family="system-ui, sans-serif">',
        '<title>Fusion icon size and background preview</title>', "<defs>", *definitions, "</defs>",
        f'<rect width="{page_width}" height="{y}" fill="#ffffff"/>', *content, "</svg>", "",
    ]).encode("utf-8")


def main(argv=None, *, asset_dir=ASSET_DIR):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="verify the checked-in artwork byte for byte")
    args = parser.parse_args(argv)
    try:
        glyphs = json.loads((asset_dir / "glyph-rong.json").read_text(encoding="utf-8"))
        files, groups = generate_assets(glyphs["weights"])
        stale = []
        for name, payload in files.items():
            path = asset_dir / name
            if args.check:
                if not path.is_file() or path.read_bytes() != payload:
                    stale.append(name)
            else:
                with atomic_open(path, binary=True) as output:
                    output.write(payload)
        if stale:
            raise ValueError(f"{', '.join(stale)} missing or stale. Run python tools/build_icons.py.")
        if not args.check:
            preview = cache_home() / "screenshots/t50/preview.svg"
            with atomic_open(preview, binary=True) as output:
                output.write(preview_svg(groups))
            print(f"Preview: {preview}")
    except (OSError, ValueError, KeyError) as error:
        print(f"build_icons: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
