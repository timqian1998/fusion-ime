"""Sudachi CSV, Unihan and Unicode radical data."""

import csv
import re
import unicodedata
from collections import defaultdict
from itertools import chain

from .chinese import HAN, HAN_CHAR, toneless

KATAKANA_TO_HIRAGANA = {cp: cp - 0x60 for cp in range(0x30A1, 0x30F7)}
KATAKANA_TO_HIRAGANA.update({ord("ヷ"): "わ゙", ord("ヸ"): "ゐ゙", ord("ヹ"): "ゑ゙",
                            ord("ヺ"): "を゙", ord("ヽ"): "ゝ", ord("ヾ"): "ゞ"})
KANA_READING = re.compile(r"[ぁ-ゖ゙゚ゝゞー]+")
OKURIGANA_TAIL = re.compile(rf"(?<={HAN}){KANA_READING.pattern}$")
KANJI_RUN = re.compile(HAN + "+")
VARIANT_FORM_SUFFIX = "+variant"
KANA_ALTERNATE_SUFFIX = "+kana-alternate"
JA_SURFACE = re.compile(rf"(?:{HAN}|[ぁ-ゖ゙゚ゝゞァ-ヺー・ヽヾ々])+")
U_ESCAPE = re.compile(r"\\u(?:\{([0-9a-fA-F]{1,6})\}|([0-9a-fA-F]{4}))")
READING_ORDER = ("kMandarin", "kTGHZ2013", "kHanyuPinlu", "kXHC1983", "kHanyuPinyin")
COMMON_MANDARIN_FIELDS = frozenset(("kMandarin", "kTGHZ2013"))
PROJECT_READING_SOURCE = "project"
VERBS = {
    "承る": ("うけたまわる", "五段-ラ行"),
    "食べる": ("たべる", "下一段-バ行"),
    "読む": ("よむ", "五段-マ行"),
    "行く": ("いく", "五段-カ行"),
    "来る": ("くる", "カ行変格"),
    "する": ("する", "サ行変格"),
}
JA_WORDS = set(
    "津波 寿司 様 用 まで 踊る 傭入 承る 見る 笑う 傚う 撓う 小食 小祠 姣麗 込む 込み "
    "結構 節句 中国 中野 田中 山田 新宿 池袋 ありがとう ナカノ タナカ ヤマダ "
    "YAMADA Yamada 東京 大阪 京都".split()
)
CORE_FIXTURE_WORDS = frozenset(("スマホ", "スマートフォン", "日本語"))

# Explicit test forms for these six verbs. Sudachi often represents the suffix
# as a separate token. For 来る the stem kanji has different readings.
COMPOUND_FORMS = {
    "承る": ("承った 承って 承らない 承ります 承ったら 承れば 承れる 承られる 承らせる",
           "うけたまわった うけたまわって うけたまわらない うけたまわります "
           "うけたまわったら うけたまわれば うけたまわれる うけたまわられる うけたまわらせる"),
    "食べる": ("食べた 食べて 食べない 食べます 食べたら 食べれば 食べられる 食べられる 食べさせる",
            "たべた たべて たべない たべます たべたら たべれば たべられる たべられる たべさせる"),
    "読む": ("読んだ 読んで 読まない 読みます 読んだら 読めば 読める 読まれる 読ませる",
           "よんだ よんで よまない よみます よんだら よめば よめる よまれる よませる"),
    "行く": ("行った 行って 行かない 行きます 行ったら 行けば 行ける 行かれる 行かせる",
           "いった いって いかない いきます いったら いけば いける いかれる いかせる"),
    "来る": ("来た 来て 来ない 来ます 来たら 来れば 来られる 来られる 来させる",
           "きた きて こない きます きたら くれば こられる こられる こさせる"),
    "する": ("した して しない します したら すれば できる される させる",
           "した して しない します したら すれば できる される させる"),
}
COMPOUND_LABELS = ("過去", "テ", "否定", "丁寧", "条件-タラ", "条件-バ", "可能", "受身", "使役")


def hiragana(text):
    return unicodedata.normalize("NFC", text).translate(KATAKANA_TO_HIRAGANA)


def display_surface(text):
    return U_ESCAPE.sub(lambda match: chr(int(match[1] or match[2], 16)), text)


def variant_spelling_reason(surface, normalized, reading, kind):
    tail = OKURIGANA_TAIL.search(normalized)
    if not tail or not reading.endswith(tail[0]):
        return None
    ending = tail[0]
    prefix = normalized[:tail.start()]
    if not surface.startswith(prefix):
        return None
    written = surface[len(prefix):]

    # Keep spellings that retain part of the ichidan stem, e.g. 生れる.
    if (kind.startswith(("上一段-", "下一段-")) and len(ending) > 1
            and ending.endswith("る") and written == "る"):
        return "omitted-okurigana"
    if kind == "形容詞" and ending == "い" and written.endswith("い"):
        extra = written[:-1]
        if KANA_READING.fullmatch(extra) and reading[:-1].endswith(extra):
            return "repeated-okurigana"
        if KANJI_RUN.fullmatch(extra):
            return "added-kanji"
    return None


def compound_kana_alternate(surface, normalized):
    # A written compound component followed by another kanji in the standard
    # spelling, e.g. 書き進める → 書きすすめる or 持て余す → 持てあます.
    for index, (written, standard) in enumerate(zip(surface, normalized)):
        if written != standard:
            break
    else:
        return False
    prefix, suffix = normalized[:index], normalized[index + 1:]
    if not suffix or not surface.endswith(suffix) or not HAN_CHAR.fullmatch(standard):
        return False
    return (HAN_CHAR.search(prefix) is not None
            and KANA_READING.fullmatch(prefix[-1:]) is not None
            and KANA_READING.fullmatch(surface[index:-len(suffix)]) is not None)


def omitted_ichidan_okurigana(surface, reading, kind, form, lemma):
    # Some short continuatives point directly to the standard lemma (明 → 明ける).
    # An ichidan stem normally keeps everything before the final る.
    if (not kind.startswith(("上一段-", "下一段-"))
            or form not in ("連用形-一般", "未然形-一般") or not lemma.endswith("る")):
        return False
    stem = lemma[:-1]
    if not stem.startswith(surface):
        return False
    missing = hiragana(stem[len(surface):])
    return KANA_READING.fullmatch(missing) is not None and reading.endswith(missing)


def sudachi_rows(records, surfaces, spelling_tags):
    for index, row in enumerate(records):
        surface, reading = display_surface(row[4]), hiragana(row[11])
        if not surface.strip() or not KANA_READING.fullmatch(reading):
            continue
        lemma_id = int(row[13]) if row[13] != "*" else index
        lemma = display_surface(surfaces[lemma_id])
        form = row[10]
        if omitted_ichidan_okurigana(surface, reading, row[9], form, lemma):
            form += VARIANT_FORM_SUFFIX
        else:
            form += spelling_tags.get(lemma_id, "")
        yield surface, reading, ",".join(row[5:9]).rstrip(",*"), row[9], form, lemma, int(row[3])


def compound_forms(verb, conjugation, cost, part_of_speech):
    surfaces, readings = COMPOUND_FORMS[verb]
    for form, reading, label in zip(surfaces.split(), readings.split(), COMPOUND_LABELS, strict=True):
        yield form, reading, part_of_speech, conjugation, "複合形-" + label, verb, cost


def lexicon_rows(records):
    # Dictionary-form IDs index the concatenated source files in build order.
    surfaces = []
    standard = set()
    alternates = []
    for index, row in enumerate(records()):
        surfaces.append(row[4])
        if row[5] not in ("動詞", "形容詞") or row[10] != "終止形-一般":
            continue
        surface, normalized = map(display_surface, (row[4], row[12]))
        reading, kind = hiragana(row[11]), row[9]
        if normalized in ("", "*", surface):
            standard.add((surface, reading, kind))
        elif variant_spelling_reason(surface, normalized, reading, kind):
            alternates.append((index, (normalized, reading, kind), VARIANT_FORM_SUFFIX))
        elif row[5] == "動詞" and compound_kana_alternate(surface, normalized):
            alternates.append((index, (normalized, reading, kind), KANA_ALTERNATE_SUFFIX))
    # Normalization also maps distinct paradigms, such as potential verbs.
    # Require a standard dictionary form with the same reading and inflection.
    spelling_tags = {index: tag for index, standard_form, tag in alternates if standard_form in standard}

    bases = {}
    for row in sudachi_rows(records(), surfaces, spelling_tags):
        surface, reading, pos, conjugation, form, lemma, cost = row
        if (surface == lemma and VERBS.get(lemma) == (reading, conjugation)
                and form == "終止形-一般"):
            bases[lemma] = min(bases.get(lemma, (cost, pos)), (cost, pos))
        yield row
    for verb, (_, conjugation) in VERBS.items():
        cost, pos = bases[verb]
        yield from compound_forms(verb, conjugation, cost, pos)


def unihan_properties(lines):
    for line in lines:
        if line.startswith("U+"):
            point, attribute, value = line.rstrip("\r\n").split("\t")
            yield chr(int(point[2:], 16)), attribute, value


def field_readings(field, values):
    if field == "kHanyuPinlu":
        ranked = [item.rstrip(")").split("(") for item in values.split()]
        return [syllable for syllable, _ in sorted(ranked, key=lambda pair: -int(pair[1]))]
    return [p for group in values.split() for p in group.split(":")[-1].split(",")]


def mandarin_index(properties):
    raw = defaultdict(dict)
    for char, field, value in properties:
        if field in READING_ORDER:
            raw[char][field] = value
    result = {}
    for char, fields in raw.items():
        readings = {}
        for field in READING_ORDER:
            if field in fields:
                for syllable in field_readings(field, fields[field]):
                    if pinyin := toneless(syllable):
                        readings.setdefault(pinyin, field)
        if readings:
            result[char] = readings
    return result, {char for char, fields in raw.items() if "kTGHZ2013" in fields}


def opencc_pairs(lines):
    for line in lines:
        content = line.partition("#")[0].strip()
        if content:
            old, variants = content.split("\t")
            for new in variants.split():
                yield old, new


def han_variant_rows(properties, japanese_variants, opencc_simplified):
    unihan = {}
    for character, field, value in properties:
        if field != "kSimplifiedVariant":
            continue
        targets = [chr(int(point.split("<")[0][2:], 16)) for point in value.split()]
        unihan[character] = character if character in targets else targets[0]
    simplified = {}
    for old, new in opencc_simplified:
        simplified.setdefault(old, new)
    simplified.update(unihan)
    japanese = {}
    for old, new in japanese_variants:
        japanese.setdefault(new, old)
    rows = []
    for character in sorted(simplified.keys() | japanese.keys()):
        old = japanese.get(character, character)
        target = simplified.get(old, old)
        if character in unihan and unihan[character] != character:
            target = unihan[character]
        traditional = character in unihan and unihan[character] != character
        if target != character or traditional:
            rows.append((character, target, traditional))
    return rows


def project_kanji_readings(lines, syllables):
    rows = csv.reader(lines, delimiter="\t", strict=True)
    if next(rows, None) != ["kanji", "mandarin", "note"]:
        raise ValueError("Expected kanji, mandarin and note columns in project reading table")
    readings = defaultdict(list)
    for line_number, row in enumerate(rows, 2):
        if len(row) != 3:
            raise ValueError(f"Malformed project reading row {line_number}")
        char, reading, note = row
        if not HAN_CHAR.fullmatch(char) or reading not in syllables or not note.strip():
            raise ValueError(f"Invalid project reading row {line_number}: {row}")
        if reading in readings[char]:
            raise ValueError(f"Duplicate project reading row {line_number}: {char} {reading}")
        readings[char].append(reading)
    return readings


def is_common_reading(source):
    return source == PROJECT_READING_SOURCE or source.rsplit(":", 1)[-1] in COMMON_MANDARIN_FIELDS


def kanji_readings(chars, mandarin, japanese_variants, simplified_variants, extra_readings=None):
    extra_readings = extra_readings or {}
    traditional = defaultdict(list)
    for old, new in japanese_variants:
        traditional[new].append(old)
    simplified = defaultdict(list)
    for old, new in simplified_variants:
        simplified[old].append(new)

    for char in sorted(set(chars) | traditional.keys()):
        readings = dict(mandarin.get(char, {}))
        if not readings:
            for old in traditional[char]:
                for variant in chain((old,), simplified[old]):
                    route = char + ">" + old + (">" + variant if variant != old else "")
                    for pinyin, field in mandarin.get(variant, {}).items():
                        readings.setdefault(pinyin, f"OpenCC:{route}:{field}")
        for pinyin in extra_readings.get(char, ()):
            if not is_common_reading(readings.get(pinyin, "")):
                readings[pinyin] = PROJECT_READING_SOURCE
        yield char, " ".join(readings), " ".join(readings.values())


def partition_kanji_readings(rows, mandarin, overrides):
    common_rows, rare_rows = [], []
    remaining = dict(overrides)
    for char, pinyin, sources in rows:
        readings = dict(zip(pinyin.split(), sources.split(), strict=True))
        preferred = {reading: source for reading, source in readings.items() if is_common_reading(source)}
        for reading, reference in remaining.pop(char, {}).items():
            if reading in readings:
                preferred[reading] = readings[reading]
            elif field := mandarin.get(reference, {}).get(reading):
                preferred[reading] = f"Whitelist:{char}>{reference}:{field}"
            else:
                raise ValueError(f"No Mandarin evidence for {char} {reading} in {reference}")
        common_rows.append((char, " ".join(preferred), " ".join(preferred.values())))
        rare = {reading: source for reading, source in readings.items() if reading not in preferred}
        if rare:
            rare_rows.append((char, " ".join(rare), " ".join(rare.values())))
    if remaining:
        raise ValueError(f"Unknown kanji in Mandarin whitelist: {sorted(remaining)}")
    return common_rows, rare_rows


def parse_radical_table(lines):
    radicals = {}
    for line in lines:
        content = line.partition("#")[0].strip()
        if content:
            number, _, code = (field.strip() for field in content.split(";"))
            radicals[number] = chr(int(code, 16))
    return radicals


def radical_rows(properties, radicals, mandarin, chars):
    rows = {}
    for char, field, value in properties:
        if field == "kRSUnicode" and char in chars:
            # The first kRSUnicode value is the primary indexing value.
            number = value.split()[0].split(".")[0]
            radical = radicals[number]
            root = radicals[number.rstrip("'")]
            reading = next(iter(mandarin.get(root, ())), "")
            rows[char] = (char, number, radical, reading[:1].upper())
    for char in sorted(chars):
        yield rows.get(char, (char, "", "", ""))
