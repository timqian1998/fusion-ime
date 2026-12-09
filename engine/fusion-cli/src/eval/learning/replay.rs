use fusion_core::{Candidate, CandidateSource, Engine, Language};
use fusion_session::{Context, Key, Modifiers, Session};
use serde::Serialize;

use super::data::Sentence;

const PHRASE_PAGES: usize = 5;
const CHARACTER_PAGES: usize = 32;

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub(super) struct Attempt {
    pub rank: Option<usize>,
    pub first: Option<String>,
    #[serde(skip)]
    pub first_full_chinese: bool,
    pub selections: Vec<Choice>,
    pub page_turns: usize,
    pub fallback: bool,
    pub committed: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(super) struct Choice {
    pub text: String,
    pub source: CandidateSource,
    pub keys: String,
}

pub(super) fn full_rank(candidates: &[Candidate], expected: &str, keys: &str) -> Option<usize> {
    candidates
        .iter()
        .position(|c| c.text == expected && c.covered_keys == keys.len())
        .map(|i| i + 1)
}

fn type_keys(
    session: &mut Session,
    engine: &mut Engine<'_>,
    keys: &str,
    context: Context<'_>,
) -> Result<(), String> {
    for key in keys.chars() {
        let view = session.key(engine, Key::Character(key), Modifiers::default(), context);
        if !view.handled || !view.commit.is_empty() {
            return Err(format!(
                "composition key {key:?} did not stay in the session"
            ));
        }
    }
    if session.view(engine, true).remaining != keys {
        return Err(format!("session did not retain the complete keys {keys:?}"));
    }
    Ok(())
}

fn find(
    session: &mut Session,
    engine: &mut Engine<'_>,
    context: Context<'_>,
    pages: usize,
    page_turns: &mut usize,
    choose: impl Fn(&[Candidate]) -> Option<usize>,
) -> Option<usize> {
    for page in 0..pages {
        if let Some(index) = choose(session.candidates()) {
            return Some(index);
        }
        if page + 1 == pages || !session.page().has_next {
            break;
        }
        let next = session
            .key(engine, Key::PageDown, Modifiers::default(), context)
            .page
            .index;
        if next != page + 1 {
            break;
        }
        *page_turns += 1;
    }
    None
}

fn select(
    session: &mut Session,
    engine: &mut Engine<'_>,
    context: Context<'_>,
    index: usize,
    selections: &mut Vec<Choice>,
) -> Result<String, String> {
    let candidate = &session.candidates()[index];
    let remaining = session.view(engine, true).remaining;
    selections.push(Choice {
        text: candidate.text.clone(),
        source: candidate.source,
        keys: remaining[..candidate.covered_keys].to_owned(),
    });
    let view = session
        .select(engine, index, context)
        .ok_or("session rejected its own candidate")?;
    Ok(view.commit.to_owned())
}

fn longest_prefix(
    candidates: &[Candidate],
    expected: &str,
    keys: &str,
    syllables: &[String],
) -> Option<usize> {
    candidates
        .iter()
        .enumerate()
        .filter_map(|(index, candidate)| {
            let count = candidate.text.chars().count();
            let consumed = keys.get(..candidate.covered_keys)?;
            let reading = syllables.get(..count)?;
            if candidate.language != Language::Chinese
                || count == 0
                || !expected.starts_with(&candidate.text)
                || (candidate.covered_keys == keys.len()) != (count == syllables.len())
                || !consumed
                    .bytes()
                    .filter(|&key| key != b'\'')
                    .eq(reading.iter().flat_map(|part| part.bytes()))
            {
                return None;
            }
            Some((count, std::cmp::Reverse(index)))
        })
        .max()
        .map(|(_, index)| index.0)
}

pub(super) fn sentence(
    engine: &mut Engine<'_>,
    row: &Sentence,
    scheme: usize,
    allow_learning: bool,
) -> Result<Attempt, String> {
    play(
        engine,
        row,
        scheme,
        Context {
            before: Some(""),
            allow_learning,
        },
        allow_learning,
    )
}

pub(super) fn segment(
    engine: &mut Engine<'_>,
    row: &Sentence,
    scheme: usize,
    context: Context<'_>,
) -> Result<Attempt, String> {
    play(engine, row, scheme, context, false)
}

fn play(
    engine: &mut Engine<'_>,
    row: &Sentence,
    scheme: usize,
    context: Context<'_>,
    learn_fallback: bool,
) -> Result<Attempt, String> {
    let keys = &row.keys[scheme];
    let syllables = &row.syllables[scheme];
    let mut session = Session::default();
    type_keys(&mut session, engine, keys, context)?;
    let mut attempt = Attempt {
        rank: full_rank(session.candidates(), &row.text, keys),
        first: session
            .candidates()
            .first()
            .map(|candidate| candidate.text.clone()),
        first_full_chinese: session.candidates().first().is_some_and(|candidate| {
            candidate.language == Language::Chinese && candidate.covered_keys == keys.len()
        }),
        ..Attempt::default()
    };
    if let Some(rank) = attempt.rank {
        attempt.committed = select(
            &mut session,
            engine,
            context,
            rank - 1,
            &mut attempt.selections,
        )?;
        return Ok(attempt);
    }
    loop {
        let view = session.view(engine, true);
        let selected = view.selected.len();
        let chars = view.selected.chars().count();
        let remaining = view.remaining.to_owned();
        let choose = |candidates: &[Candidate]| {
            longest_prefix(
                candidates,
                &row.text[selected..],
                &remaining,
                &syllables[chars..],
            )
        };
        let Some(index) = find(
            &mut session,
            engine,
            context,
            PHRASE_PAGES,
            &mut attempt.page_turns,
            choose,
        ) else {
            break;
        };
        let commit = select(
            &mut session,
            engine,
            context,
            index,
            &mut attempt.selections,
        )?;
        if !commit.is_empty() {
            attempt.committed = commit;
            return Ok(attempt);
        }
        if session.view(engine, true).selected.len() <= selected {
            return Err("prefix selection did not advance the composition".into());
        }
    }
    // The marked prefix was never inserted. Start again with one syllable per commit.
    attempt.fallback = true;
    session.key(engine, Key::Escape, Modifiers::default(), context);
    for (character, keys) in row.text.chars().zip(syllables) {
        let before = [context.before.unwrap_or_default(), &attempt.committed].concat();
        let context = Context {
            before: Some(&before),
            allow_learning: learn_fallback,
        };
        type_keys(&mut session, engine, keys, context)?;
        let expected = character.to_string();
        let Some(index) = find(
            &mut session,
            engine,
            context,
            CHARACTER_PAGES,
            &mut attempt.page_turns,
            |candidates| full_rank(candidates, &expected, keys).map(|rank| rank - 1),
        ) else {
            break;
        };
        let commit = select(
            &mut session,
            engine,
            context,
            index,
            &mut attempt.selections,
        )?;
        attempt.committed.push_str(&commit);
    }
    Ok(attempt)
}

#[cfg(test)]
mod tests {
    use fusion_cli::DictionaryPack;
    use fusion_core::{SelectionFeedback, Settings};

    use super::*;

    #[test]
    fn exact_learned_word_beats_model_but_keeps_explicit_selection() {
        let pack = DictionaryPack::fixtures().unwrap();
        let mut engine = Engine::new(Settings::default());
        engine.attach_dictionaries(pack.views());
        let query = fusion_core::Query {
            keys: "zhongguo",
            context_before_cursor: "",
            limit: fusion_session::PAGE_SIZE,
        };
        let original = engine.candidates(query).remove(0);
        assert_eq!(original.text, "中国");
        let learned = Candidate {
            text: "仲国".into(),
            source: CandidateSource::UserDictionary,
            ..original.clone()
        };
        for candidate in [&learned, &original] {
            engine.record_selection(SelectionFeedback {
                keys: query.keys,
                candidate,
                allow_learning: true,
            });
            assert_eq!(engine.candidates(query)[0].text, candidate.text);
        }
    }

    #[test]
    fn correct_prefix_must_consume_the_matching_syllables() {
        let example = |text: &str, covered_keys| Candidate {
            text: text.into(),
            language: Language::Chinese,
            covered_keys,
            reading: String::new(),
            source: CandidateSource::Dictionary,
            score: 0.0,
            annotation: None,
            alternate_origins: Vec::new(),
        };
        let candidates = [
            example("西安", 4),
            example("西", 2),
            example("西安", 5),
            example("西", 3),
        ];
        let syllables = ["xi".into(), "an".into(), "ren".into()];
        assert_eq!(
            longest_prefix(&candidates, "西安人", "xi'anren", &syllables),
            Some(2)
        );
        assert_eq!(full_rank(&candidates, "西安", "xi'an"), Some(3));
    }
}
