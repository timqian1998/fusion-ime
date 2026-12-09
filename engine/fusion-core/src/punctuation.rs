//! Platform-independent punctuation and composition-key decisions.

use crate::{
    InputMode, Language, Settings, pinyin,
    ranking::{is_han, is_kana},
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PunctuationMode {
    #[default]
    FollowLanguage,
    AlwaysHalfwidth,
    AlwaysFullwidth,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Context<'a> {
    /// None means that the application did not provide text. Some("") is readable.
    pub before: Option<&'a str>,
    pub last_language: Option<Language>,
    /// Language of the candidate just committed for this key; overrides context.
    pub candidate_language: Option<Language>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct State {
    pub double_quote_open: bool,
    pub single_quote_open: bool,
    /// The ASCII space immediately before the cursor was inserted by the IME.
    pub automatic_space: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Punctuation {
    pub text: String,
    /// Number of Unicode scalar values to delete immediately before the cursor.
    pub delete_before: usize,
    pub language: Language,
    pub reason: Reason,
    /// Apply only after the punctuation has been committed.
    pub next_state: State,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    HalfwidthMode,
    Candidate,
    Kana,
    JapanesePunctuation,
    ChinesePunctuation,
    PreviousJapaneseCommit,
    NearbyKana,
    Han,
    Latin,
    NumericSeparator,
    LastCommit,
    DefaultChinese,
    RepeatToggle,
}

// Pairs are ordered Chinese, Japanese, as in the literal mappings below.
const DOUBLE_QUOTES: [(char, char); 2] = [('“', '”'), ('“', '”')];
const SINGLE_QUOTES: [(char, char); 2] = [('‘', '’'), ('‘', '’')];
const FULLWIDTH_COMMA: &str = "，";
const IDEOGRAPHIC_COMMA: &str = "、";

// English and empty cells preserve the key when following the language.
const MAPPINGS: &[(char, &str, &str)] = &[
    (',', FULLWIDTH_COMMA, FULLWIDTH_COMMA),
    ('.', "。", "。"),
    ('?', "？", "？"),
    ('!', "！", "！"),
    (':', "：", "："),
    (';', "；", "；"),
    ('\\', "、", ""),
    ('(', "（", "（"),
    (')', "）", "）"),
    ('<', "《", ""),
    ('>', "》", ""),
    ('[', "【", "「"),
    (']', "】", "」"),
    ('{', "", "『"),
    ('}', "", "』"),
    ('^', "……", ""),
    ('_', "——", ""),
    ('$', "￥", ""),
    ('~', "～", "〜"),
    ('\u{60}', "·", ""),
    ('/', "", "・"),
    ('-', "", "ー"),
];

pub fn punctuate(
    key: char,
    context: Context<'_>,
    settings: &Settings,
    state: State,
) -> Punctuation {
    let key = halfwidth_key(key);
    let (language, reason) = if settings.punctuation_mode == PunctuationMode::AlwaysHalfwidth {
        (Language::English, Reason::HalfwidthMode)
    } else if let Some(language) = context.candidate_language {
        let language = punctuation_language(language);
        if settings.languages.enabled(language) {
            (language, Reason::Candidate)
        } else {
            context_language(key, context, settings.languages.japanese)
        }
    } else {
        context_language(key, context, settings.languages.japanese)
    };
    let style = match settings.punctuation_mode {
        PunctuationMode::AlwaysHalfwidth => Style::Halfwidth,
        _ if reason == Reason::NumericSeparator => Style::Halfwidth,
        PunctuationMode::AlwaysFullwidth => Style::Fullwidth,
        _ if language == Language::English && settings.languages.english => Style::Halfwidth,
        _ => Style::FollowLanguage,
    };
    let language = if style == Style::Fullwidth && language == Language::English {
        Language::Chinese
    } else {
        enabled_language(language, settings)
    };
    render(key, context, state, language, reason, style)
}

/// Compute the next form of an inserted punctuation mark. Supply the context and
/// state from immediately before the original insertion, so a quote keeps its
/// opening or closing role. Any automatic space was handled by the original edit.
pub fn alternate_punctuation(
    key: char,
    context: Context<'_>,
    settings: &Settings,
    state: State,
    inserted: &Punctuation,
) -> Option<Punctuation> {
    if settings.punctuation_mode == PunctuationMode::AlwaysHalfwidth
        || inserted.reason == Reason::NumericSeparator
    {
        return None;
    }
    let key = halfwidth_key(key);
    if key == ',' {
        let (text, language) = match inserted.text.as_str() {
            FULLWIDTH_COMMA => (IDEOGRAPHIC_COMMA, Language::Japanese),
            IDEOGRAPHIC_COMMA => (",", Language::English),
            "," => (FULLWIDTH_COMMA, Language::Chinese),
            _ => return None,
        };
        return Some(Punctuation {
            text: text.to_owned(),
            delete_before: inserted.text.chars().count(),
            language: enabled_language(language, settings),
            reason: Reason::RepeatToggle,
            next_state: inserted.next_state,
        });
    }
    let mut other = if !inserted.text.eq(key.encode_utf8(&mut [0; 4])) {
        render(
            key,
            context,
            state,
            enabled_language(Language::English, settings),
            Reason::RepeatToggle,
            Style::Halfwidth,
        )
    } else if settings.punctuation_mode == PunctuationMode::AlwaysFullwidth {
        punctuate(key, context, settings, state)
    } else {
        let language = if settings.languages.japanese
            && (inserted.language == Language::Japanese
                || context.candidate_language == Some(Language::Japanese)
                || context_language(key, context, true).0 == Language::Japanese)
        {
            Language::Japanese
        } else {
            Language::Chinese
        };
        render(
            key,
            context,
            state,
            language,
            Reason::RepeatToggle,
            Style::FollowLanguage,
        )
    };
    other.reason = Reason::RepeatToggle;
    other.delete_before = inserted.text.chars().count();
    (other.text != inserted.text).then_some(other)
}

#[derive(PartialEq, Eq)]
enum Style {
    FollowLanguage,
    Halfwidth,
    Fullwidth,
}

fn render(
    key: char,
    context: Context<'_>,
    mut state: State,
    language: Language,
    reason: Reason,
    style: Style,
) -> Punctuation {
    let halfwidth = style == Style::Halfwidth;
    let delete_before = usize::from(
        halfwidth
            && key.is_ascii_punctuation()
            && state.automatic_space
            && context.before.is_none_or(|before| before.ends_with(' ')),
    );
    state.automatic_space = false;
    let column = usize::from(language == Language::Japanese);
    let text = match key {
        '"' => paired_quote(
            key,
            context.before,
            DOUBLE_QUOTES[column],
            &mut state.double_quote_open,
            halfwidth,
        ),
        '\'' => paired_quote(
            key,
            context.before,
            SINGLE_QUOTES[column],
            &mut state.single_quote_open,
            halfwidth,
        ),
        _ if halfwidth => key.to_string(),
        _ => MAPPINGS
            .iter()
            .find(|&&(input, _, _)| input == key)
            .map(|&(_, zh, ja)| {
                if language == Language::Japanese && (!ja.is_empty() || style != Style::Fullwidth) {
                    ja
                } else {
                    zh
                }
            })
            .filter(|text| !text.is_empty())
            .map_or_else(
                || {
                    if style == Style::Fullwidth && key.is_ascii_punctuation() {
                        // ASCII punctuation has a counterpart in the Unicode fullwidth block.
                        char::from_u32(u32::from(key) + 0xfee0).unwrap().to_string()
                    } else {
                        key.to_string()
                    }
                },
                str::to_owned,
            ),
    };
    Punctuation {
        text,
        delete_before,
        language,
        reason,
        next_state: state,
    }
}

fn halfwidth_key(key: char) -> char {
    let ascii = u32::from(key).checked_sub(0xfee0).and_then(char::from_u32);
    ascii.filter(char::is_ascii_punctuation).unwrap_or(key)
}

fn paired_quote(
    key: char,
    before: Option<&str>,
    (open, close): (char, char),
    is_open: &mut bool,
    halfwidth: bool,
) -> String {
    let close_next = before.map_or(*is_open, |before| {
        before
            .chars()
            .rev()
            .take(500)
            .take_while(|ch| !matches!(ch, '\n' | '\r'))
            .fold(0, |balance, ch| {
                balance + i32::from(ch == open) - i32::from(ch == close)
            })
            > 0
    });
    if halfwidth {
        // An ASCII quote leaves any existing fullwidth pair open.
        *is_open = close_next;
        key.to_string()
    } else {
        *is_open = !close_next;
        if close_next { close } else { open }.to_string()
    }
}

fn punctuation_language(language: Language) -> Language {
    match language {
        Language::Other => Language::English,
        language => language,
    }
}

fn enabled_language(language: Language, settings: &Settings) -> Language {
    if settings.languages.enabled(language) {
        language
    } else {
        Language::Chinese
    }
}

fn context_language(key: char, context: Context<'_>, japanese: bool) -> (Language, Reason) {
    let mut previous = context.before.unwrap_or_default().chars().rev();
    let skip = |ch: char| ch.is_whitespace() || ch == '。';
    let mut nearest = previous.by_ref().find(|&ch| !skip(ch));
    if nearest.is_some_and(is_digit) && matches!(key, '.' | ',' | ':') {
        return (Language::English, Reason::NumericSeparator);
    }
    if nearest.is_some_and(|ch| is_digit(ch) || ch.is_ascii_punctuation()) {
        // Skip halfwidth punctuation and numeric suffixes when looking for a language.
        nearest = previous
            .by_ref()
            .find(|&ch| !skip(ch) && !is_digit(ch) && !ch.is_ascii_punctuation());
    }
    match nearest {
        Some('、' | '「' | '」' | '『' | '』' | '・' | '〜' | '｢' | '｣' | '､' | '･') => {
            (Language::Japanese, Reason::JapanesePunctuation)
        }
        Some(ch) if is_kana(ch) => (Language::Japanese, Reason::Kana),
        Some(
            '，' | '；' | '：' | '？' | '！' | '“' | '”' | '‘' | '’' | '（' | '）' | '《' | '》'
            | '【' | '】' | '…' | '—' | '￥' | '·' | '～',
        ) => (Language::Chinese, Reason::ChinesePunctuation),
        Some(ch) if is_han(ch) => {
            if japanese && context.last_language == Some(Language::Japanese) {
                (Language::Japanese, Reason::PreviousJapaneseCommit)
            } else if japanese && previous.take(20).any(|ch| ch != '・' && is_kana(ch)) {
                (Language::Japanese, Reason::NearbyKana)
            } else {
                (Language::Chinese, Reason::Han)
            }
        }
        Some(ch) if is_latin(ch) => (Language::English, Reason::Latin),
        _ => context
            .last_language
            .map_or((Language::Chinese, Reason::DefaultChinese), |lang| {
                (punctuation_language(lang), Reason::LastCommit)
            }),
    }
}

fn is_digit(ch: char) -> bool {
    ch.is_ascii_digit() || matches!(ch, '０'..='９')
}

fn is_latin(ch: char) -> bool {
    ch.is_ascii_alphabetic()
        || ch.is_alphabetic()
            && matches!(ch, '\u{00c0}'..='\u{02af}' | '\u{1d00}'..='\u{1dbf}'
                | '\u{1e00}'..='\u{1eff}' | '\u{2c60}'..='\u{2c7f}' | '\u{a720}'..='\u{a7ff}'
                | '\u{ab30}'..='\u{ab6f}' | '\u{fb00}'..='\u{fb06}'
                | '\u{ff21}'..='\u{ff5a}' | '\u{10780}'..='\u{107bf}'
                | '\u{1df00}'..='\u{1dfff}')
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompositionAction {
    Punctuation,
    SchemeKey,
    PinyinSeparator,
    AuxiliaryGuide,
    RomajiLongVowel,
    Verbatim,
    CandidateSelection,
}

/// Classify a punctuation or number key before appending it to the composition.
pub fn composition_action(key: char, keys: &str, settings: &Settings) -> CompositionAction {
    use CompositionAction::*;
    if is_digit(key) {
        return CandidateSelection;
    }
    if keys.is_empty() {
        return Punctuation;
    }
    if address_key(key) && (key == '@' || is_verbatim_composition(keys)) {
        return Verbatim;
    }
    match &settings.input_mode {
        InputMode::Shuangpin { scheme_id } if pinyin::shuangpin_uses_key(scheme_id, key) => {
            SchemeKey
        }
        InputMode::FullPinyin if key == '\'' => PinyinSeparator,
        InputMode::FullPinyin
            if settings.pinyin.auxiliary.enabled && key == settings.pinyin.auxiliary.guide =>
        {
            AuxiliaryGuide
        }
        _ if key == '-' && settings.languages.japanese => RomajiLongVowel,
        _ => Punctuation,
    }
}

fn address_key(ch: char) -> bool {
    matches!(ch, '.' | ':' | '/' | '@' | '-' | '_')
}

/// Recognize partial URLs and email addresses, without validating them.
pub fn is_verbatim_composition(keys: &str) -> bool {
    let prefix_len = keys.bytes().take_while(u8::is_ascii_alphabetic).count();
    let (prefix, suffix) = keys.split_at(prefix_len);
    (suffix.chars().next().is_none_or(address_key)
        && ["www", "http", "https", "ftp"]
            .iter()
            .any(|seed| seed.eq_ignore_ascii_case(prefix)))
        || suffix.contains('@')
        || (suffix.contains('.')
            && keys.as_bytes().windows(3).any(|part| {
                part[0].is_ascii_alphabetic() && part[1] == b'.' && part[2].is_ascii_alphabetic()
            }))
}

#[cfg(test)]
mod tests;
