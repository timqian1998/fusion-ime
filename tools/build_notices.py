"""Generate the release notices from packaged dictionary provenance and Cargo."""

import argparse
from collections import defaultdict
import csv
import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess
import sys
from textwrap import dedent
from urllib.parse import urljoin
from zipfile import ZIP_DEFLATED, ZipFile

try:
    from tools.data.storage import ROOT, atomic_open, cache_home
except ModuleNotFoundError:  # python tools/build_notices.py
    from data.storage import ROOT, atomic_open, cache_home


TARGETS = {
    "macOS": ("aarch64-apple-darwin", "fusion-ffi"),
    "Windows": ("x86_64-pc-windows-msvc", "fusion-tsf"),
}
# Match Kind in fusion-core. Only the first section (JSON provenance) is read.
DICTIONARIES = (
    "zh_lexicon", "zh_bigram", "ja_lexicon", "ja_kanji_mandarin", "loanwords",
    "en_words", "radical_aux", "ja_mixed", "en_bigram", "ja_bigram",
)
PERMISSIVE = {
    "MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib",
    "Unicode-3.0", "CC0-1.0", "CC-BY-4.0", "CC-BY-2.0-FR",
}
PROJECT_LICENSES = {
    "项目自有数据", "项目自有数据（自编部分）", "GPL-3.0-only（项目自编，随项目授权）",
}
DATA_LICENSES = {
    # The attribution and license link are sufficient for the aggregate
    # statistics derived from FineWeb-2. The database and its contents are not shipped.
    "ODC-BY-1.0": set(),
    "CC-BY-3.0": {"CC-BY-3.0"},
    "CC-BY-2.0-FR OR CC0-1.0，按句": {"CC-BY-2.0-FR", "CC0-1.0"},
    "CC-BY-2.0-FR OR CC0-1.0，按句；含公有领域 Tanaka Corpus": {"CC-BY-2.0-FR", "CC0-1.0"},
    "公共数据利用规约 1.0（可按 CC BY 4.0 使用）": {"CC-BY-4.0"},
    "Apache-2.0；保留 UniDic BSD 来源声明": {"Apache-2.0", "BSD-3-Clause"},
    "Apache-2.0；保留 NEologd 来源声明": {"Apache-2.0"},
}
DATA_CREDITS = {
    "aosp-pinyinime": "Copyright (c) 2009, The Android Open Source Project。词表转成 UTF-8，统一拼音和权重。",
    "aishell-1-transcript": "AISHELL-1 由 Beijing Shell Shell Technology Co., Ltd. 发布。使用其转写做词频和二元统计。",
    "jieba-dict": "Copyright (c) 2013 Sun Junyi。合并词形和词频。",
    "thuocl": "Copyright (c) 2018 THUNLP。筛选词形并用于词频校准。",
    "mozillazg-pinyin-data": "Copyright (c) 2016 mozillazg。使用并规范化普通话字符读音。",
    "mozillazg-phrase-pinyin-data": "Copyright (c) 2017 mozillazg。使用并规范化短语读音。",
    "opencc-japanese-variants": "Open Chinese Convert（OpenCC）及其贡献者。使用 JPVariants 和 TSCharacters 生成字形映射。",
    "unidic-loanwords": "Copyright (c) 2011-2013, The UniDic Consortium。筛选外来语、合并表记并提取原词。",
    "wold-japanese": "Christopher K. Schmidt (2009), Japanese vocabulary，收录于 Martin Haspelmath 和 Uri Tadmor（编）的 World Loanword Database，Max Planck Institute for Evolutionary Anthropology, Leipzig。筛选直接借词关系并补注来源语言。",
    "zhwikinews-articles": "中文维基新闻各原页贡献者。筛选已发布的文章并统计词频和词对。逐篇标题和修订号见归因附件。",
}
PUBLISHED_ATTRIBUTION = {
    "ja_bigram.next.attribution.tsv": "ja_bigram.attribution.tsv",
    "ja_word_freq.next.attribution.tsv": "ja_word_freq.attribution.tsv",
    "zh_bigram.next.tatoeba-attribution.tsv": "zh_bigram.attribution.tsv",
}
ARTIFACT = "third-party-attribution.zip"
PROJECT_TREE = "https://github.com/timqian1998/fusion-ime/blob/main/"
DATA_HEADING = "## 正式词典数据\n"
PROJECT_NOTICE = """# 融合输入法第三方声明

由 `python tools/build_notices.py` 生成。

Copyright (c) 2026 timqian1998（融合输入法项目所有者）。
项目开源版本采用 GPL-3.0-only。GPL 正文见 [LICENSE](LICENSE)。
第三方组件分别适用下文所列许可。
"""
ICON_NOTICE = """## 应用图标

「融」字字形取自 Adobe 思源黑体简体中文（Source Han Sans SC 2.005R）。
© 2014–2025 Adobe，SIL Open Font License 1.1。应用仅分发图标成品，字体文件没有打包。
[上游许可](https://github.com/adobe-fonts/source-han-sans/blob/2.005R/LICENSE.txt)

"""
ASSETS = ROOT / "tools/notices"
FIXTURES = ROOT / "data/fixtures"
LICENSE_URLS = {
    "Apache-2.0": "https://www.apache.org/licenses/LICENSE-2.0.txt",
    "CC-BY-2.0-FR": "https://creativecommons.org/licenses/by/2.0/fr/legalcode",
    "CC-BY-3.0": "https://creativecommons.org/licenses/by/3.0/legalcode",
    "CC-BY-4.0": "https://creativecommons.org/licenses/by/4.0/legalcode.txt",
    "CC0-1.0": "https://creativecommons.org/publicdomain/zero/1.0/legalcode.txt",
    "Unicode-3.0": "https://www.unicode.org/license.txt",
}


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def code_licenses(expression):
    """Select one permitted OR branch and keep all requirements of AND."""
    tokens = iter(re.findall(r"\(|\)|[^\s()]+", expression))
    token = next(tokens, None)

    def advance():
        nonlocal token
        token = next(tokens, None)

    def atom():
        current = token
        advance()
        if current == "(":
            result = either()
            if token != ")":
                raise ValueError(f"invalid license expression: {expression}")
            advance()
            return result
        if current is None or not re.fullmatch(r"[\w.-]+", current) or current in {"AND", "OR"}:
            raise ValueError(f"invalid license expression: {expression}")
        return {current} if current in PERMISSIVE else None

    def both():
        result = atom()
        while token == "AND":
            advance()
            right = atom()
            result = None if result is None or right is None else result | right
        return result

    def either():
        result = both()
        while token == "OR":
            advance()
            right = both()
            if result is None or right is not None and ("MIT" in right, -len(right)) > (
                "MIT" in result, -len(result)
            ):
                result = right
        return result

    result = either()
    if token is not None or result is None:
        raise ValueError(f"unapproved or unknown license: {expression!r}")
    return result


def dictionary_metadata(path, expected_kind):
    with path.open("rb") as stream:
        magic, _, kind, size = struct.unpack("<8sHHI", stream.read(16))
        stream.seek(24)
        offset, length = struct.unpack("<II", stream.read(8))
        if (magic != b"FIMEDICT" or kind != expected_kind or path.stat().st_size != size
                or offset != 80 or not 0 < length <= min(size - offset, 1024 * 1024)):
            raise ValueError(f"{path}: invalid dictionary metadata section")
        stream.seek(offset)
        metadata = json.loads(stream.read(length))
    if metadata.get("bundle_ok") is not True or not metadata.get("inputs"):
        raise ValueError(f"{path}: missing approved dictionary provenance")
    return metadata["inputs"]


def validated_sources(manifest, dictionaries):
    by_source = defaultdict(set)
    attributions = set()
    rejected = defaultdict(set)
    for dictionary, inputs in dictionaries.items():
        for item in inputs:
            name, provenance = item["tsv"], item["provenance"]
            ids = provenance["source_ids"]
            if provenance.get("bundle_ok") is not True or not ids:
                raise ValueError(f"{dictionary}: missing approved provenance for {name}")
            for source_id in ids:
                # The pinned Python wheel supplies system.dic to the offline
                # tokenizer. Only corpus counts and the separately listed Small
                # and Core CSVs flow into these two TSVs.
                if (source_id == "sudachidict-core-python"
                        and name in {"ja_word_freq.tsv", "ja_bigram.tsv"}
                        and manifest.get(source_id, {}).get("role") == "tool"
                        and isinstance(provenance.get("tokenizer"), dict)
                        and provenance["tokenizer"].get("SudachiDict-core")
                        and {"sudachidict-small", "sudachidict-core"} <= set(ids)):
                    continue
                if manifest.get(source_id, {}).get("bundle_ok") is not True:
                    rejected[source_id].add(dictionary)
                by_source[source_id].add(dictionary)
            refs = provenance.get("attribution", [])
            attributions.update([refs] if isinstance(refs, str) else refs)
    if rejected:
        details = "; ".join(f"{key}: {', '.join(sorted(value))}"
                            for key, value in sorted(rejected.items()))
        raise ValueError(f"dictionary sources without bundle_ok=true: {details}")
    return by_source, attributions


def collect_data(home, manifest, check):
    dictionaries = {}
    missing = []
    for kind, name in enumerate(DICTIONARIES, 1):
        path = home / "dict" / f"{name}.dict"
        try:
            dictionaries[path.name] = dictionary_metadata(path, kind)
        except FileNotFoundError:
            missing.append(path.name)
    sources, refs = validated_sources(manifest, dictionaries)
    attributions = {}
    for name in sorted(refs):
        if not re.fullmatch(r"[a-z0-9_.-]+\.tsv", name):
            raise ValueError(f"invalid attribution filename: {name!r}")
        published = PUBLISHED_ATTRIBUTION.get(name, name)
        path = home / "build" / published
        if not path.is_file():
            path = path.with_name(name)
        if path.is_file():
            attributions[published] = path
        else:
            missing.append(name)
    if missing:
        message = f"incomplete dictionary metadata or attribution: {', '.join(missing)}"
        if check:
            print(f"Skipping dictionary notices comparison ({message}).")
            return None
        raise ValueError(message)
    return sources, sorted(attributions.items())


def runtime_packages(metadata, root_name):
    packages = {p["id"]: p for p in metadata["packages"]}
    members = set(metadata["workspace_members"])
    root, = (p for p in members if packages[p]["name"] == root_name)
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    seen = set()
    pending = [root]
    while pending:
        package_id = pending.pop()
        if package_id in seen:
            continue
        seen.add(package_id)
        package = packages[package_id]
        if any("proc-macro" in target["kind"] for target in package["targets"]):
            continue
        if package_id not in members:
            yield package
        pending.extend(dep["pkg"] for dep in nodes[package_id]["deps"]
                       if any(kind["kind"] is None for kind in dep["dep_kinds"]))


def collect_crates(targets=TARGETS):
    by_id = {}
    for platform, (target, root_name) in targets.items():
        metadata = json.loads(subprocess.check_output([
            "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target,
        ], cwd=ROOT))
        for package in runtime_packages(metadata, root_name):
            if package["id"] not in by_id:
                by_id[package["id"]] = package, []
            by_id[package["id"]][1].append(platform)
    return sorted(by_id.values(), key=lambda pair: (pair[0]["name"], pair[0]["version"]))


def crate_license(package, license_id, selected):
    root = Path(package["manifest_path"]).parent
    files = {path.name.lower(): path for path in root.iterdir() if path.is_file()}
    aliases = {
        "Apache-2.0": ("apache", "apache-2.0"), "BSD-3-Clause": ("bsd", "bsd-3-clause", "whatwg"),
        "Unicode-3.0": ("unicode", "unicode-3.0"),
    }.get(license_id, (license_id.lower(),))
    names = [f"license-{alias}{ext}" for alias in aliases for ext in ("", ".txt", ".md")]
    if len(selected) == 1:
        if package.get("license_file"):
            return (root / package["license_file"]).read_text(encoding="utf-8")
        names += ["license", "license.txt", "license.md", "copying"]
    for name in names:
        if name in files:
            return files[name].read_text(encoding="utf-8")
    fallback = ASSETS / f"{license_id.lower()}.txt"
    if fallback.is_file():
        return fallback.read_text(encoding="utf-8")
    raise ValueError(f"{package['name']}: missing text for {license_id}")


def block(text):
    return f"\n````text\n{text.strip()}\n````\n"


def mit_parts(text):
    text = dedent(text).strip()
    prefix, separator, body = text.partition("Permission is hereby granted")
    if not separator:
        raise ValueError("unrecognized MIT license text")
    copyright_lines = [s for s in prefix.splitlines()
                       if s.strip() and s.strip() not in {"MIT License", "The MIT License (MIT)"}]
    return copyright_lines, separator + body


def render_code(crates, *, web=False):
    introduction = (
        "以下是网页试打 `fusion_web.wasm` 的普通依赖。" if web else
        "macOS 对应 arm64 的 `fusion-ffi` 静态库。Windows 对应 x64 的 "
        "`fusion_tsf.dll` 与 `fusion-settings.exe`。表中列出目标二进制的普通依赖。"
    )
    rows = ["", "## Rust 二进制依赖", "",
            introduction,
            "", "| crate | 版本 | Cargo 声明 | 采用许可 | 平台 |", "| --- | --- | --- | --- | --- |"]
    texts = defaultdict(dict)
    extras = {}
    for package, platforms in crates:
        name, version = package["name"], package["version"]
        label = f"{name} {version}"
        expression = package.get("license") or ""
        try:
            selected = code_licenses(expression)
        except ValueError as error:
            raise ValueError(f"{label}: {error}") from error
        rows.append(f"| {name} | {version} | {expression} | {' AND '.join(sorted(selected))} | "
                    f"{'、'.join(platforms)} |")
        for license_id in selected:
            text = crate_license(package, license_id, selected)
            if license_id == "MIT":
                copyright_lines, text = mit_parts(text)
                if copyright_lines:
                    extras[label] = "\n".join(copyright_lines)
            # Prefer the original crate text, even when equivalent terms use
            # different line wrapping or trailing punctuation.
            key = " ".join(text.split()).rstrip(".")
            texts[license_id].setdefault(key, ([], text))[0].append(label)
        root = Path(package["manifest_path"]).parent
        for path in sorted(root.iterdir()):
            if path.is_file() and path.name.lower() in {"copyright", "notice", "notice.txt", "notice.md"}:
                extras[f"{label} · {path.name}"] = path.read_text(encoding="utf-8")
    for label, text in sorted(extras.items()):
        rows += ["", f"**{label}**", block(text)]
    for license_id, variants in sorted(texts.items()):
        rows += ["", f"### {license_id}"]
        for labels, text in variants.values():
            rows += ["", "适用于 " + "、".join(labels) + "。", block(text)]
    return "\n".join(rows).rstrip() + "\n\n"


def attribution_details(paths):
    authors = set()
    rows = []
    for name, path in paths:
        with path.open(encoding="utf-8", newline="") as stream:
            reader = csv.reader(stream, delimiter="\t", quoting=csv.QUOTE_NONE)
            header = next(reader, [])
            if header not in (["sentence_id", "author"], ["revision_id", "title"]):
                raise ValueError(f"{path}: invalid attribution header")
            count = 0
            for identifier, credit in reader:
                if not identifier.isdecimal():
                    raise ValueError(f"{path}: invalid attribution ID")
                count += 1
                if header == ["sentence_id", "author"] and credit:
                    authors.add(credit)
            if not count:
                raise ValueError(f"{path}: missing attribution rows")
        with path.open("rb") as stream:
            checksum = hashlib.file_digest(stream, "sha256").hexdigest()
        rows.append(f"- `{name}` · {count:,} 条 · SHA-256 `{checksum}`")
    return sorted(authors, key=lambda name: (name.casefold(), name)), rows


def render_data(manifest, sources, paths, code, *, web=False):
    if web:
        rows = ["## 网页试打词典", "",
                "网页词典从正式词典筛选常用条目。来源根据实际分发词典内嵌的构建元数据列出。"]
    else:
        rows = [DATA_HEADING.rstrip(), "",
                "来源取自 10 份正式词典内嵌的构建元数据。下列文件名省略 `.dict` 后缀。"]
    licenses = set()
    for source_id, dictionaries in sorted(sources.items()):
        source = manifest[source_id]
        expression = source["license"]
        url = urljoin(PROJECT_TREE, source["url"]) if web else source["url"]
        if expression not in PROJECT_LICENSES:
            licenses.update(DATA_LICENSES[expression] if expression in DATA_LICENSES
                            else code_licenses(expression))
        rows += ["", f"### {source['name']}", "",
                 f"- 来源 ID 与版本 · `{source_id}` · {source['version']}",
                 f"- 许可证 · {expression}",
                 f"- 词典 · {', '.join(name.removesuffix('.dict') for name in sorted(dictionaries))}",
                 f"- [来源]({url})"]
        if link := source.get("license_url"):
            if web:
                link = urljoin(PROJECT_TREE, link)
            rows.append(f"- [上游许可与声明]({link})")
        for credit in (DATA_CREDITS.get(source_id), source.get("notes")):
            if credit:
                rows.append(f"- {credit}")

    if paths:
        authors, files = attribution_details(paths)
        rows += ["", "### 语料归因", "",
                 f"逐句作者及逐篇修订索引见 [归因附件]({ARTIFACT})。"
                 "Tatoeba 语料用于分词和频次统计。"
                 "以 `sentence_id` 补全 `https://tatoeba.org/en/sentences/show/{sentence_id}` 可查询原句及署名。"
                 "空作者字段沿用原快照，日语含公有领域 Tanaka Corpus。"
                 "中文维基新闻以 `revision_id` 补全 `https://zh.wikinews.org/wiki/Special:PermanentLink/{revision_id}`，"
                 "贡献者见原页历史。", "", *files]
        if authors:
            rows += ["", "Tatoeba 贡献者账号", block("\n".join(authors))]

    if {"sudachidict-small", "sudachidict-core"} & sources.keys():
        legal = (FIXTURES / "sudachi-legal.txt").read_text(encoding="utf-8")
        rows += ["", "### SudachiDict 上游声明（UniDic、NEologd）", block(legal)]
        # The LEGAL notice already reproduces UniDic's exact BSD text.
        licenses.discard("BSD-3-Clause")
    elif "BSD-3-Clause" in licenses and "unidic-loanwords" in sources:
        rows += ["", "### BSD-3-Clause · UniDic",
                 block((FIXTURES / "unidic-bsd.txt").read_text(encoding="utf-8"))]
        licenses.discard("BSD-3-Clause")

    rows += ["", "### 词典适用的许可正文"]
    for license_id in sorted(licenses):
        if f"\n### {license_id}\n" in code and license_id != "Unicode-3.0":
            rows += ["", f"- {license_id} 正文见上文同名小节。"]
            continue
        paths_by_id = {"Apache-2.0": FIXTURES / "apache-2.0.txt",
                       "Unicode-3.0": FIXTURES / "unicode-license.txt"}
        path = paths_by_id.get(license_id, ASSETS / f"{license_id.lower()}.txt")
        rows += ["", f"#### {license_id}"]
        if url := LICENSE_URLS.get(license_id):
            rows += ["", f"[发布方正文]({url})"]
        rows.append(block(path.read_text(encoding="utf-8")))
    return "\n".join(rows).rstrip() + "\n"


def write_attribution(destination, paths):
    with atomic_open(destination, binary=True) as stream:
        with ZipFile(stream, "w", compression=ZIP_DEFLATED) as archive:
            for name, path in paths:
                archive.write(path, name)


def run(home, output, manifest, crates, check=False, attribution=None):
    data = collect_data(home, manifest, check)
    code = PROJECT_NOTICE + render_code(crates) + ICON_NOTICE
    contents = code if data is None else code + render_data(manifest, *data, code)
    if check:
        actual = output.read_bytes()
        if data is None:
            marker = DATA_HEADING.encode()
            if marker in actual:
                actual = actual.split(marker, 1)[0]
        if actual != contents.encode("utf-8"):
            raise ValueError(f"{output.name} is stale. Run python tools/build_notices.py with the release cache.")
    else:
        with atomic_open(output) as stream:
            stream.write(contents)
    if attribution is not None:
        if data is None:
            raise ValueError("an attribution archive requires complete dictionary provenance")
        write_attribution(attribution, data[1])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="compare against the existing notice")
    parser.add_argument("--notice-path", type=Path, default=ROOT / "THIRD_PARTY_NOTICES.md",
                        help="read or write the notice at this path")
    parser.add_argument("--attribution-dir", type=Path, metavar="DIR",
                        help="write the attribution archive alongside a release package")
    args = parser.parse_args()
    try:
        manifest = {source["id"]: source for source in read_json(ROOT / "data/sources.json")}
        archive = None if args.attribution_dir is None else args.attribution_dir / ARTIFACT
        run(cache_home(), args.notice_path, manifest,
            collect_crates(), args.check, archive)
    except (OSError, ValueError, KeyError, TypeError, struct.error, subprocess.CalledProcessError) as error:
        print(f"build_notices: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
