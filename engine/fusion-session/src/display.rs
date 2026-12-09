use std::borrow::Cow;

use fusion_core::{Candidate, CandidateSource, Engine, Language, pinyin::EdgeKind};

#[derive(Debug, PartialEq, Eq)]
pub enum DisplayNote<'a> {
    Kana(&'a str),
    Loanword(&'a str),
}

/// The loanword or kana note as displayed by the Windows and web candidate lists.
pub fn candidate_display_note(candidate: &Candidate) -> Option<DisplayNote<'_>> {
    if let Some(annotation) = loanword_annotation(candidate)
        // An English candidate whose loanword note is the word itself needs no note.
        .filter(|text| !text.eq_ignore_ascii_case(&candidate.text))
    {
        return Some(DisplayNote::Loanword(annotation));
    }
    if needs_kana_note(candidate) {
        return Some(DisplayNote::Kana(&candidate.reading));
    }
    None
}

/// Display the unconverted part of the active composition.
pub fn composition_reading(
    engine: &Engine<'_>,
    keys: &str,
    forced: Option<Language>,
    first: Option<&Candidate>,
) -> String {
    if let Some(candidate) = first.filter(|candidate| {
        candidate.source == CandidateSource::Autocorrect
            && !candidate.reading.is_empty()
            && keys.is_char_boundary(candidate.covered_keys)
            && candidate.covered_keys != 0
    }) {
        let suffix = &keys[candidate.covered_keys..];
        return if suffix.is_empty() {
            candidate.reading.clone()
        } else {
            format!("{} {suffix}", candidate.reading)
        };
    }
    let language = forced.or_else(|| first.map(|candidate| candidate.language));
    if matches!(language, Some(Language::Japanese | Language::English)) {
        return keys.to_owned();
    }
    if language == Some(Language::Other)
        && first.is_some_and(|candidate| candidate.source != CandidateSource::RawInput)
    {
        return keys.to_owned();
    }
    // Use the candidate's own pinyin for complete conversions, including
    // when the engine chose a different segmentation or a fuzzy reading.
    if let Some(candidate) = first.filter(|candidate| candidate.language == Language::Chinese)
        && candidate.covered_keys == keys.len()
        && !candidate.reading.is_empty()
    {
        return candidate.reading.clone();
    }
    let normalized = keys.to_ascii_lowercase();
    let Ok(lattice) = engine.parse_pinyin(&normalized) else {
        return keys.to_owned();
    };
    let Some(path) = lattice.top_paths(1).pop() else {
        return keys.to_owned();
    };
    let mut reading = String::new();
    for edge in path.edges {
        if !reading.is_empty() {
            reading.push(' ');
        }
        reading.push_str(match edge.kind {
            EdgeKind::Initial | EdgeKind::Incomplete => &keys[edge.start..edge.end],
            EdgeKind::Exact | EdgeKind::Fuzzy => edge.syllable,
        });
    }
    reading
}

/// The optional gray label shown alongside the text that will be committed.
// `Engine` is invariant over its dictionary lifetime, so the note borrows the
// candidate and the dictionaries separately.
pub fn candidate_note<'a, 'dict: 'a>(
    engine: &Engine<'dict>,
    candidate: &'a Candidate,
) -> Cow<'a, str> {
    if let Some(annotation) = loanword_annotation(candidate) {
        return loanword_note(&candidate.text, annotation);
    }
    if needs_kana_note(candidate) {
        return Cow::Borrowed(&candidate.reading);
    }
    candidate_shape_note(engine, candidate).unwrap_or_default()
}

/// The shape note for shells that already render their own loanword and kana notes.
pub fn candidate_shape_note<'dict>(
    engine: &Engine<'dict>,
    candidate: &Candidate,
) -> Option<Cow<'dict, str>> {
    if candidate.language != Language::Chinese || is_loanword(candidate) {
        return None;
    }
    engine.auxiliary_hint(&candidate.text)
}

fn loanword_note<'a>(text: &str, annotation: &'a str) -> Cow<'a, str> {
    // The annotation consists of an optional language label, the original
    // spelling, and an optional wasei-eigo label.
    let (language_label, rest) = match annotation
        .strip_prefix('〔')
        .and_then(|note| note.split_once('〕'))
    {
        Some((label, _)) => annotation.split_at("〔".len() + label.len() + "〕".len()),
        None => ("", annotation),
    };
    let original = rest.strip_suffix("〔和製英語〕").unwrap_or(rest);
    let spelling = original.trim();
    let same_spelling = spelling.eq_ignore_ascii_case(text)
        || spelling
            .chars()
            .flat_map(char::to_lowercase)
            .eq(text.chars().flat_map(char::to_lowercase));
    if text.is_empty() || !same_spelling {
        return Cow::Borrowed(annotation);
    }
    let suffix = &rest[original.len()..];
    match (language_label, suffix) {
        ("", label) | (label, "") => Cow::Borrowed(label),
        _ => Cow::Owned(format!("{language_label}{suffix}")),
    }
}

fn is_loanword(candidate: &Candidate) -> bool {
    matches!(
        candidate.source,
        CandidateSource::Loanword | CandidateSource::LoanwordByOriginal
    )
}

fn loanword_annotation(candidate: &Candidate) -> Option<&str> {
    // A dictionary match can retain a loanword annotation for the same spelling.
    candidate.annotation.as_deref().filter(|note| {
        !note.is_empty() && (candidate.language == Language::Japanese || is_loanword(candidate))
    })
}

/// Show the full kana reading of a Japanese candidate that contains kanji.
/// A loanword annotation takes precedence when present.
pub fn needs_kana_note(candidate: &Candidate) -> bool {
    candidate.language == Language::Japanese
        && loanword_annotation(candidate).is_none()
        && candidate.text.chars().any(is_kanji)
        && !candidate.reading.is_empty()
        && candidate.reading.chars().all(is_kana)
}

fn is_kanji(c: char) -> bool {
    matches!(c, '々' | '〆' | '〇'
        | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{2ebef}'
        | '\u{2ebf0}'..='\u{2ee5f}' | '\u{2f800}'..='\u{2fa1f}'
        | '\u{30000}'..='\u{323af}')
}

fn is_kana(c: char) -> bool {
    matches!(c, '\u{3041}'..='\u{309f}' | '\u{30a1}'..='\u{30ff}'
        | '\u{31f0}'..='\u{31ff}' | '\u{ff66}'..='\u{ff9f}'
        | '\u{1b000}'..='\u{1b16f}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_core::{Engine, Settings};

    #[test]
    fn japanese_candidates_with_kanji_show_the_full_kana_reading() {
        let engine = Engine::new(Settings::default());
        let mut candidate = engine.raw_input_candidate("栄和").unwrap();
        candidate.language = Language::Japanese;
        candidate.source = CandidateSource::Dictionary;
        for (text, reading) in [
            ("栄和", "えいわ"),
            ("人々", "ひとびと"),
            ("食べる", "たべる"),
            ("書いた", "かいた"),
            ("高い", "たかい"),
            ("消しゴム", "けしごむ"),
        ] {
            candidate.text = text.into();
            candidate.reading = reading.into();
            assert!(needs_kana_note(&candidate), "{text}");
            assert_eq!(candidate_note(&engine, &candidate), reading, "{text}");
        }
        for (language, text, reading) in [
            (Language::Japanese, "たべる", "たべる"),
            (Language::Japanese, "ゴム", "ごむ"),
            (Language::Japanese, "食べる", ""),
            (Language::Japanese, "食べる", "taberu"),
            (Language::Chinese, "食", "た"),
            (Language::English, "English", "いんぐりっしゅ"),
        ] {
            candidate.language = language;
            candidate.text = text.into();
            candidate.reading = reading.into();
            assert!(!needs_kana_note(&candidate), "{text}");
            assert_eq!(candidate_note(&engine, &candidate), "", "{text}");
        }
    }

    #[test]
    fn loanword_annotations_take_precedence_over_kana_readings() {
        let engine = Engine::new(Settings::default());
        let mut candidate = engine.raw_input_candidate("消しゴム").unwrap();
        candidate.language = Language::Japanese;
        candidate.reading = "けしごむ".into();
        for source in [CandidateSource::Dictionary, CandidateSource::Loanword] {
            candidate.source = source;
            candidate.annotation = Some("〔蘭〕gom".into());
            assert!(!needs_kana_note(&candidate));
            assert_eq!(candidate_note(&engine, &candidate), "〔蘭〕gom");
            candidate.annotation = Some(String::new());
            assert!(needs_kana_note(&candidate));
        }
    }

    #[test]
    fn loanword_notes_keep_labels_and_omit_the_repeated_spelling() {
        let engine = Engine::new(Settings::default());
        let mut candidate = engine.raw_input_candidate("arubaito").unwrap();
        candidate.language = Language::Other;
        candidate.source = CandidateSource::Loanword;
        for (text, annotation, expected) in [
            ("Arbeit", "〔德〕ARBEIT", "〔德〕"),
            ("convenience", "Convenience", ""),
            ("pão", "〔葡〕PÃO", "〔葡〕"),
            ("laptop", "〔英〕Laptop〔和製英語〕", "〔英〕〔和製英語〕"),
            ("laptop", "laptop〔和製英語〕", "〔和製英語〕"),
            ("アルバイト", "〔德〕Arbeit", "〔德〕Arbeit"),
            ("air", "air conditioner", "air conditioner"),
            ("英", "〔英〕", "〔英〕"),
        ] {
            candidate.text = text.into();
            candidate.annotation = Some(annotation.into());
            assert_eq!(candidate_note(&engine, &candidate), expected);
        }
    }
}
