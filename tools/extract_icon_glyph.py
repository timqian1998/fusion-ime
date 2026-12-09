"""Extract the two pinned Source Han Sans SC outlines for the Fusion icon."""

import sys

if __package__:
    from .data.storage import ROOT, cache_home, download, fingerprint, write_json
else:
    from data.storage import ROOT, cache_home, download, fingerprint, write_json


RELEASE = "2.005R"
REPOSITORY = "https://github.com/adobe-fonts/source-han-sans"
FONT_URL = f"https://raw.githubusercontent.com/adobe-fonts/source-han-sans/{RELEASE}/OTF/SimplifiedChinese"
SHA256 = {
    "Bold": "df2b90f5bcc6d01dfc964cec5f6d535d6b6aebd26ed7fd79a9c1b3f2112fcb6b",
    "Heavy": "6374b11bc4c2cd4bd7be1a1d64cf5047906c8a6a025c64e023c6792e50ba985e",
}
CHARACTER = "\u878d"


def verified_font(directory, name, url, sha256):
    def verify(stream):
        if fingerprint(stream)["sha256"] != sha256:
            raise ValueError(f"{name}: unexpected SHA-256")

    path = directory / name
    if path.is_file():
        with path.open("rb") as stream:
            verify(stream)
    else:
        download(url, path, verify)
    return path


def outline(font):
    from fontTools.pens.areaPen import AreaPen
    from fontTools.pens.boundsPen import BoundsPen
    from fontTools.pens.recordingPen import DecomposingRecordingPen

    glyphs = font.getGlyphSet()
    glyph_name = font.getBestCmap()[ord(CHARACTER)]
    recording = DecomposingRecordingPen(glyphs)
    glyphs[glyph_name].draw(recording)
    bounds = BoundsPen(glyphs)
    recording.replay(bounds)

    verbs = {"moveTo": "M", "lineTo": "L", "qCurveTo": "Q", "curveTo": "C", "closePath": "Z"}
    contours = []
    for operator, points in recording.value:
        verb = verbs[operator]
        if verb == "M":
            area = AreaPen(glyphs)
            commands = []
        coordinates = [value for point in points for value in point]
        if any(int(value) != value for value in coordinates):
            raise ValueError(f"{glyph_name}: expected integral coordinates")
        commands.append([verb, *map(int, coordinates)])
        getattr(area, operator)(*points)
        if verb == "Z":
            if not area.value:
                raise ValueError(f"{glyph_name}: empty contour")
            contours.append({"direction": "ccw" if area.value > 0 else "cw", "commands": commands})

    return {
        "glyph_name": glyph_name,
        "units_per_em": font["head"].unitsPerEm,
        "bounds": list(map(int, bounds.bounds)),
        "contours": contours,
    }


def main():
    try:
        from fontTools.ttLib import TTFont
    except ModuleNotFoundError:
        print("extract_icon_glyph: install the fonttools pin in tools/requirements.txt", file=sys.stderr)
        return 1

    directory = cache_home() / "raw" / f"source-han-sans-{RELEASE.lower()}"
    result = {
        "character": CHARACTER,
        "codepoint": "U+878D",
        "coordinates": "font units, y up; directions as viewed with y up",
        "source": {
            "family": "Source Han Sans SC",
            "release": RELEASE,
            "release_url": f"{REPOSITORY}/releases/tag/{RELEASE}",
            "copyright": "© 2014–2025 Adobe",
            "license": "OFL-1.1",
            "license_url": f"{REPOSITORY}/blob/{RELEASE}/LICENSE.txt",
        },
        "weights": {},
    }
    try:
        for weight, sha256 in SHA256.items():
            name = f"SourceHanSansSC-{weight}.otf"
            url = f"{FONT_URL}/{name}"
            with TTFont(verified_font(directory, name, url, sha256)) as font:
                result["weights"][weight.lower()] = {
                    "url": url,
                    "sha256": sha256,
                    "font_version": font["name"].getDebugName(5),
                    **outline(font),
                }
        write_json(ROOT / "assets/icon/glyph-rong.json", result)
    except (OSError, ValueError, KeyError) as error:
        print(f"extract_icon_glyph: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
