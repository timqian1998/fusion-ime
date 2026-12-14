use super::{Context, Language, Reason, punctuation_language};
use crate::ranking::{is_han, is_kana};

const CLOSERS: [char; 6] = ['”', '’', '）', '」', '"', ')'];

#[derive(Default)]
struct Sentence {
    first_letter: Option<Language>,
    cjk_letters: usize,
    latin_words: usize,
    english_function_word: bool,
    chinese_function_word: bool,
    cjk_mark: bool,
}

impl Sentence {
    fn add_cjk(&mut self, count: usize) {
        self.first_letter.get_or_insert(Language::Chinese);
        self.cjk_letters += count;
    }

    fn add_latin(&mut self, function_word: bool) {
        self.first_letter.get_or_insert(Language::English);
        self.latin_words += 1;
        self.english_function_word |= function_word;
    }

    fn language(&self) -> Option<Language> {
        // A title can open a Chinese sentence: "This Is Us 很好看", "to B 和 to C 的业务".
        let needed_words = if self.chinese_function_word {
            self.cjk_letters + 1
        } else {
            self.cjk_letters.div_ceil(2)
        };
        self.first_letter.map(|first| {
            if !self.cjk_mark
                && (self.cjk_letters == 0
                    || first == Language::English
                        && self.english_function_word
                        && self.latin_words >= needed_words)
            {
                Language::English
            } else {
                Language::Chinese
            }
        })
    }
}

pub(super) fn context_language(context: Context<'_>) -> (Language, Reason) {
    let mut sentence = Sentence::default();
    let mut previous = None;
    let mut text = context.before.unwrap_or_default();
    while let Some(ch) = text.chars().next() {
        if is_latin(ch) || ch.is_numeric() {
            let (word, latin) = word_prefix(text);
            let rest = &text[word.len()..];
            if rest.starts_with(['.', '@', ':', '_', '+'])
                && let Some(address) = address_prefix(text)
            {
                // An address counts as one word, without supplying a function word.
                sentence.add_latin(false);
                text = &text[address.len()..];
            } else {
                if latin {
                    sentence.add_latin(is_english_function_word(word));
                }
                text = rest;
            }
            continue;
        }

        text = &text[ch.len_utf8()..];
        let newline = matches!(ch, '\r' | '\n');
        let ends_sentence = match ch {
            '\r' | '\n' | '。' | '！' | '？' | '!' | '?' => true,
            '…' if text.starts_with('…') => {
                text = &text['…'.len_utf8()..];
                true
            }
            '.' => {
                text.trim_start_matches(CLOSERS)
                    .chars()
                    .next()
                    .is_none_or(|next| next.is_whitespace() || is_cjk_letter(next))
                    && sentence.language() == Some(Language::English)
            }
            _ => false,
        };
        if ends_sentence {
            previous = sentence.language().or(previous);
            sentence = Sentence::default();
            if !newline {
                text = text.trim_start_matches(CLOSERS);
            }
        } else if is_cjk_letter(ch) {
            sentence.add_cjk(1);
            sentence.chinese_function_word |= "的了是很这那我你他她们吗呢吧啊".contains(ch);
        } else if "，、；：（）《》【】「」『』￥".contains(ch) {
            sentence.cjk_mark = true;
        }
    }

    if let Some(candidate) = context.candidate_language.map(punctuation_language) {
        if sentence.first_letter.is_none() {
            return (candidate, Reason::CandidateCommit);
        }
        if candidate == Language::Chinese {
            sentence.add_cjk(2);
        } else {
            sentence.add_latin(false);
        }
    }

    match sentence.language().or(previous) {
        Some(Language::English) => (Language::English, Reason::LatinContext),
        Some(_) => (Language::Chinese, Reason::CjkContext),
        None => context
            .last_language
            .map_or((Language::Chinese, Reason::DefaultChinese), |language| {
                (punctuation_language(language), Reason::PreviousCommit)
            }),
    }
}

fn is_cjk_letter(ch: char) -> bool {
    is_han(ch) || is_kana(ch) && ch.is_alphabetic()
}

fn is_latin(ch: char) -> bool {
    ch.is_ascii_alphabetic()
        || matches!(ch, '\u{00c0}'..='\u{02af}' | '\u{1d00}'..='\u{1dbf}'
                | '\u{1e00}'..='\u{1eff}' | '\u{2c60}'..='\u{2c7f}' | '\u{a720}'..='\u{a7ff}'
                | '\u{ab30}'..='\u{ab6f}' | '\u{fb00}'..='\u{fb06}'
                | '\u{ff21}'..='\u{ff5a}' | '\u{10780}'..='\u{107bf}'
                | '\u{1df00}'..='\u{1dfff}')
            && ch.is_alphabetic()
}

fn word_prefix(text: &str) -> (&str, bool) {
    let mut chars = text.char_indices().peekable();
    let mut latin = false;
    while let Some((index, ch)) = chars.next() {
        if is_latin(ch) {
            latin = true;
        } else if !(ch.is_numeric()
            || matches!(ch, '\'' | '’' | '-' | '_')
                && chars.peek().is_some_and(|&(_, next)| {
                    is_latin(next) || matches!(ch, '-' | '_') && next.is_numeric()
                }))
        {
            return (&text[..index], latin);
        }
    }
    (text, latin)
}

fn address_prefix(text: &str) -> Option<&str> {
    let scheme = ["https://", "http://", "ftp://"]
        .into_iter()
        .find(|scheme| {
            text.get(..scheme.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(scheme))
        })
        .map_or(0, str::len);
    let rest = &text[scheme..];
    let host_len = rest
        .bytes()
        .take_while(|&byte| byte.is_ascii_alphanumeric() || b".@_+-".contains(&byte))
        .count();
    let authority = rest[..host_len].trim_end_matches('.');
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let domain = host.rsplit_once('.').is_some_and(|(name, suffix)| {
        !name.is_empty()
            && suffix.len() >= 2
            && suffix.bytes().all(|byte| byte.is_ascii_alphabetic())
    });
    if host.is_empty() || scheme == 0 && !domain {
        return None;
    }

    let end = scheme + authority.len();
    let tail = &text[end..];
    let path = tail.starts_with(['/', '?', '#'])
        || tail
            .strip_prefix(':')
            .is_some_and(|port| port.as_bytes().first().is_some_and(u8::is_ascii_digit));
    let path_len = if path {
        tail.bytes()
            .take_while(|&byte| {
                byte.is_ascii_alphanumeric() || b"-._~:/?#@!$&*+,;=%".contains(&byte)
            })
            .count()
    } else {
        0
    };
    Some(text[..end + path_len].trim_end_matches(['.', ',', ';', ':', '!', '?']))
}

fn is_english_function_word(word: &str) -> bool {
    let mut buffer = [0; 8];
    let lowercase = if word.is_ascii() {
        let Some(bytes) = buffer.get_mut(..word.len()) else {
            return false;
        };
        bytes.copy_from_slice(word.as_bytes());
        bytes
    } else {
        // The curly apostrophe commonly replaces ASCII in English contractions.
        let mut len = 0;
        for ch in word.chars() {
            if len == buffer.len() || !(ch.is_ascii() || ch == '’') {
                return false;
            }
            buffer[len] = if ch == '’' { b'\'' } else { ch as u8 };
            len += 1;
        }
        &mut buffer[..len]
    };
    lowercase.make_ascii_lowercase();
    matches!(
        &*lowercase,
        b"a" | b"about"
            | b"after"
            | b"all"
            | b"am"
            | b"an"
            | b"and"
            | b"any"
            | b"are"
            | b"as"
            | b"at"
            | b"be"
            | b"been"
            | b"before"
            | b"but"
            | b"by"
            | b"can"
            | b"could"
            | b"did"
            | b"do"
            | b"does"
            | b"for"
            | b"from"
            | b"had"
            | b"has"
            | b"have"
            | b"he"
            | b"her"
            | b"here"
            | b"him"
            | b"his"
            | b"how"
            | b"i"
            | b"if"
            | b"in"
            | b"into"
            | b"is"
            | b"it"
            | b"its"
            | b"may"
            | b"me"
            | b"might"
            | b"more"
            | b"most"
            | b"must"
            | b"my"
            | b"no"
            | b"not"
            | b"of"
            | b"on"
            | b"one"
            | b"only"
            | b"or"
            | b"our"
            | b"out"
            | b"over"
            | b"same"
            | b"she"
            | b"should"
            | b"so"
            | b"some"
            | b"such"
            | b"than"
            | b"that"
            | b"the"
            | b"their"
            | b"them"
            | b"then"
            | b"there"
            | b"these"
            | b"they"
            | b"this"
            | b"those"
            | b"to"
            | b"too"
            | b"under"
            | b"until"
            | b"up"
            | b"us"
            | b"very"
            | b"was"
            | b"we"
            | b"were"
            | b"what"
            | b"when"
            | b"where"
            | b"which"
            | b"who"
            | b"why"
            | b"will"
            | b"with"
            | b"would"
            | b"you"
            | b"your"
            | b"i'm"
            | b"i'd"
            | b"i'll"
            | b"it's"
            | b"we're"
            | b"don't"
            | b"can't"
            | b"let's"
    )
}
