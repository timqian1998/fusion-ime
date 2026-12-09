"""Extract UniDic lemmas and supplemental loanword evidence."""

import re
import unicodedata
import xml.etree.ElementTree as ET
from collections import Counter, defaultdict

KATAKANA = re.compile(r"[ァ-ヺー][ァ-ヺー・ヽヾ]*")
XML_LANG = "{http://www.w3.org/XML/1998/namespace}lang"
ORIGINAL_NOTE = re.compile(r"\s*[（(]([^()（）]+)[)）]$")
WOLD_LANGUAGES = {
    "Dutch": "nld", "English": "eng", "French": "fra", "German": "deu",
    "Portuguese": "por", "Spanish": "spa",
}
# UniDic uses the English cognate for the beer sense; WOLD records the Dutch donor.
WOLD_ORIGINAL_ALIASES = {("ビール", "beer"): "bier"}
LANGUAGE_PATTERNS = {
    "deu": re.compile(r"ß|\barbeit\b|schaft\b|\bsch[lnmrw][a-zäöü]+(?<!ina)(?<!cki)\b", re.IGNORECASE),
    "fra": re.compile(r"œ|eaux\b|ière\b|çais(?:e)?\b|\beau\s+de\b|"
                      r"\b(?:croissant|caf[eé] au lait|rendez[- ]vous|déjà vu)\b", re.IGNORECASE),
    "por": re.compile(r"(?:ão|ões|ãe|ães)\b|\b(?:bossa nova|portugu[eê]s)\b", re.IGNORECASE),
    "spa": re.compile(r"ñ|[¡¿]", re.IGNORECASE),
}


def wold_rows(forms, borrowings, katakana_only=True):
    japanese = {}
    for row in forms:
        spelling = unicodedata.normalize("NFC", row["original_script"].strip())
        if row["Language_ID"] == "Japanese" and spelling and (not katakana_only or KATAKANA.fullmatch(spelling)):
            japanese[row["ID"]] = spelling
    for row in borrowings:
        if row["Target_Form_ID"] in japanese and row["Source_relation"] == "immediate":
            yield (japanese[row["Target_Form_ID"]], row["Source_languoid"], row["Source_word"],
                   "", "wold-japanese:" + row["ID"])


def original_key(text):
    # This key is only used for matching evidence. Output keeps UniDic's original.
    normalized = unicodedata.normalize("NFKD", text.strip().casefold())
    return "".join(ch for ch in normalized if not unicodedata.combining(ch))


def wold_language_index(rows):
    index = defaultdict(set)
    for spelling, language, original, _, source in rows:
        if language:
            index[spelling].add((original_key(original), WOLD_LANGUAGES.get(language, language), source))
    return index


def infer_language(original, spellings, wold, unique_headword=""):
    key = original_key(original)
    evidence = {
        (language, source)
        for spelling in spellings
        for known, language, source in wold.get(spelling, ())
        if key and known == WOLD_ORIGINAL_ALIASES.get((spelling, key), key)
    }
    if not evidence and unique_headword:
        evidence = {(language, source) for _, language, source in wold.get(unique_headword, ())}
    languages = {language for language, _ in evidence}
    if len(languages) == 1:
        return languages.pop(), "|".join(sorted({source for _, source in evidence}))
    if not evidence:
        matches = [lang for lang, pattern in LANGUAGE_PATTERNS.items() if pattern.search(original)]
        if len(matches) == 1:
            return matches[0], "spelling"
    return "eng?", ""


def unidic_rows(records, wold):
    groups = {}
    for row in records:
        if row[16] != "外":
            continue
        lemma = row[11]
        if lemma not in groups:
            form, _, original = lemma.partition("-")
            original = original.strip()
            note = ""
            if match := ORIGINAL_NOTE.search(original):
                note = match[1].strip()
                original = original[:match.start()].rstrip()
            katakana = unicodedata.normalize("NFKC", form)
            if not KATAKANA.fullmatch(katakana):
                katakana = row[10]  # lForm: lemma reading for non-katakana headwords
            groups[lemma] = katakana, original, note, {form}, set()
        _, _, _, spellings, parts = groups[lemma]
        # orth and orthBase: the actual writing and the unsuffixed writing.
        spellings.update(value for value in (row[12], row[14]) if value and value != "*")
        parts.add(",".join(part for part in row[4:8] if part != "*"))

    headwords = Counter(group[0] for group in groups.values())
    for lemma in sorted(groups):
        katakana, original, note, spellings, parts = groups[lemma]
        language, evidence = infer_language(original, spellings | {katakana}, wold,
                                            katakana if headwords[katakana] == 1 else "")
        yield (katakana, "|".join(sorted(spellings)), original, note, "|".join(sorted(parts)),
               language, "", evidence)


def jmdict_entry(entry):
    entry_id = entry.findtext("ent_seq")
    spellings = {node.text for node in entry.findall("k_ele/keb")}
    readings = entry.findall("r_ele")
    for number, sense in enumerate(entry.findall("sense"), 1):
        accepted_spelling = {node.text for node in sense.findall("stagk")} or spellings
        accepted_reading = {node.text for node in sense.findall("stagr")}
        katakana = set()
        for reading in readings:
            kana = reading.findtext("reb")
            if accepted_reading and kana not in accepted_reading:
                continue
            restricted = {node.text for node in reading.findall("re_restr")}
            applicable = accepted_spelling & restricted if restricted else accepted_spelling
            if reading.find("re_nokanji") is not None:
                applicable = set()
            if sense.find("stagk") is not None and not applicable:
                continue
            if applicable or not spellings or reading.find("re_nokanji") is not None:
                katakana.update(word for word in applicable if KATAKANA.fullmatch(word))
                if KATAKANA.fullmatch(kana):
                    katakana.add(kana)
        for original in sense.findall("lsource"):
            provenance = f"jmdict-loanwords:{entry_id}:{number}"
            if original.get("ls_type") == "part":
                provenance += ":part"
            for word in sorted(katakana):
                yield (word, original.get(XML_LANG, "eng"), (original.text or "").strip(),
                       str(original.get("ls_wasei") == "y").lower(), provenance)


def jmdict_rows(stream):
    events = ET.iterparse(stream, events=("start", "end"))
    _, root = next(events)
    for event, node in events:
        if event == "end" and node.tag == "entry":
            yield from jmdict_entry(node)
            root.remove(node)
