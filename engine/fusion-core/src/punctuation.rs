//! Platform-independent punctuation and composition-key decisions.

use crate::{InputMode, Language, Settings, pinyin};

mod sentence;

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
    /// Language of the candidate just committed for this key, counted at the end
    /// of the current sentence.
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
    ForcedHalfwidth,
    CandidateCommit,
    CjkContext,
    LatinContext,
    PreviousCommit,
    DefaultChinese,
    RepeatToggle,
}

const FULLWIDTH_COMMA: &str = "，";
const IDEOGRAPHIC_COMMA: &str = "、";

// Unmapped keys preserve their literal form in FollowLanguage mode.
const MAPPINGS: &[(char, &str)] = &[
    (',', FULLWIDTH_COMMA),
    ('.', "。"),
    ('?', "？"),
    ('!', "！"),
    (':', "："),
    (';', "；"),
    ('\\', IDEOGRAPHIC_COMMA),
    ('(', "（"),
    (')', "）"),
    ('<', "《"),
    ('>', "》"),
    ('[', "【"),
    (']', "】"),
    ('^', "……"),
    ('_', "——"),
    ('$', "￥"),
    ('~', "～"),
    ('\u{60}', "·"),
];

pub fn punctuate(
    key: char,
    context: Context<'_>,
    settings: &Settings,
    state: State,
) -> Punctuation {
    let key = halfwidth_key(key);
    if settings.punctuation_mode == PunctuationMode::AlwaysHalfwidth {
        return render(
            key,
            context,
            settings,
            state,
            Reason::ForcedHalfwidth,
            Style::Halfwidth,
        );
    }
    let (language, reason) = sentence::context_language(context);
    let style = match settings.punctuation_mode {
        PunctuationMode::AlwaysFullwidth => Style::Fullwidth,
        _ if language == Language::English && settings.languages.english => Style::Halfwidth,
        _ => Style::FollowLanguage,
    };
    render(key, context, settings, state, reason, style)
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
    if settings.punctuation_mode == PunctuationMode::AlwaysHalfwidth {
        return None;
    }
    let key = halfwidth_key(key);
    if key == ',' {
        let (text, language) = match inserted.text.as_str() {
            FULLWIDTH_COMMA => (IDEOGRAPHIC_COMMA, Language::Chinese),
            IDEOGRAPHIC_COMMA => (",", Style::Halfwidth.language(settings)),
            "," => (FULLWIDTH_COMMA, Language::Chinese),
            _ => return None,
        };
        return Some(Punctuation {
            text: text.to_owned(),
            delete_before: inserted.text.chars().count(),
            language,
            reason: Reason::RepeatToggle,
            next_state: inserted.next_state,
        });
    }
    let style = if !inserted.text.eq(key.encode_utf8(&mut [0; 4])) {
        Style::Halfwidth
    } else if settings.punctuation_mode == PunctuationMode::AlwaysFullwidth {
        Style::Fullwidth
    } else {
        Style::FollowLanguage
    };
    let mut other = render(key, context, settings, state, Reason::RepeatToggle, style);
    other.delete_before = inserted.text.chars().count();
    (other.text != inserted.text).then_some(other)
}

#[derive(PartialEq, Eq)]
enum Style {
    FollowLanguage,
    Halfwidth,
    Fullwidth,
}

impl Style {
    fn language(&self, settings: &Settings) -> Language {
        if *self == Self::Halfwidth && settings.languages.english {
            Language::English
        } else {
            Language::Chinese
        }
    }
}

fn render(
    key: char,
    context: Context<'_>,
    settings: &Settings,
    mut state: State,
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
    let text = match key {
        '"' => paired_quote(
            key,
            context.before,
            ('“', '”'),
            &mut state.double_quote_open,
            halfwidth,
        ),
        '\'' => paired_quote(
            key,
            context.before,
            ('‘', '’'),
            &mut state.single_quote_open,
            halfwidth,
        ),
        _ if halfwidth => key.to_string(),
        _ => MAPPINGS
            .iter()
            .find_map(|&(input, text)| (input == key).then_some(text))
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
        language: style.language(settings),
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
        Language::Chinese | Language::Japanese => Language::Chinese,
        Language::English | Language::Other => Language::English,
    }
}

fn is_digit(ch: char) -> bool {
    ch.is_ascii_digit() || matches!(ch, '０'..='９')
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
