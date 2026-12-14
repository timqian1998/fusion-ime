use std::ffi::OsString;

use fusion_core::{
    InputMode, Language, Settings, pinyin,
    punctuation::{self, CompositionAction, Context, PunctuationMode, State},
};

const HELP: &str = "Usage: fusion-cli punct --key CHAR [OPTIONS]

Punctuation follows the language of the current sentence by default.
Chinese and Japanese sentences use Chinese punctuation. English sentences use halfwidth.

Options:
  --before TEXT             Readable text before the cursor (omitted if unavailable)
  --last-language LANG      Language of the last IME commit (zh, ja, en, other)
  --candidate-language LANG Language of the candidate appended to the sentence (zh, ja, en, other)
  --automatic-space         Mark the immediately preceding space as IME-inserted
  --double-open             The previous double quote was opening
  --single-open             The previous single quote was opening
  --halfwidth               Always use halfwidth punctuation
  --fullwidth               Always use fullwidth punctuation
  --compose KEYS            Classify a key during composition
  --scheme ID               quanpin (default), xiaohe, weiruan, or another scheme
  --aux                     Enable the full-pinyin auxiliary guide
  --aux-guide CHAR          Set the auxiliary guide (default [)
  -h, --help                Print help";

pub fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let args = super::pinyin::strings(args)?;
    if args == ["--help"] || args == ["-h"] {
        println!("{HELP}");
        return Ok(());
    }
    let mut settings = Settings::default();
    let mut context = Context::default();
    let mut state = State::default();
    let mut key = None;
    let mut composition = None;
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| format!("missing value for {arg}"))
        };
        match arg {
            "--key" => key = Some(character(value()?)?),
            "--before" => context.before = Some(value()?),
            "--last-language" => context.last_language = Some(language(value()?)?),
            "--candidate-language" => context.candidate_language = Some(language(value()?)?),
            "--automatic-space" => state.automatic_space = true,
            "--double-open" => state.double_quote_open = true,
            "--single-open" => state.single_quote_open = true,
            "--halfwidth" => settings.punctuation_mode = PunctuationMode::AlwaysHalfwidth,
            "--fullwidth" => settings.punctuation_mode = PunctuationMode::AlwaysFullwidth,
            "--compose" => composition = Some(value()?),
            "--scheme" => {
                let id = value()?;
                settings.input_mode = if id == "quanpin" {
                    InputMode::FullPinyin
                } else {
                    InputMode::Shuangpin {
                        scheme_id: id.to_owned(),
                    }
                };
            }
            "--aux" => settings.pinyin.auxiliary.enabled = true,
            "--aux-guide" => settings.pinyin.auxiliary.guide = character(value()?)?,
            _ => return Err(format!("unknown option: {arg}")),
        }
    }
    let key = key.ok_or("missing --key")?;
    pinyin::validate_settings(&settings).map_err(|error| error.to_string())?;
    if let Some(keys) = composition {
        let action = punctuation::composition_action(key, keys, &settings);
        println!("action={action:?}");
        if action == CompositionAction::Verbatim {
            println!("candidate={:?}", format!("{keys}{key}"));
        }
        if action != CompositionAction::Punctuation {
            return Ok(());
        }
    }
    let result = punctuation::punctuate(key, context, &settings, state);
    println!(
        "text={:?} delete_before={} language={:?} reason={:?} double_open={} single_open={}",
        result.text,
        result.delete_before,
        result.language,
        result.reason,
        result.next_state.double_quote_open,
        result.next_state.single_quote_open,
    );
    Ok(())
}

fn character(value: &str) -> Result<char, String> {
    let mut chars = value.chars();
    chars
        .next()
        .filter(|_| chars.next().is_none())
        .ok_or_else(|| format!("expected one character, got {value:?}"))
}

fn language(value: &str) -> Result<Language, String> {
    match value {
        "zh" => Ok(Language::Chinese),
        "ja" => Ok(Language::Japanese),
        "en" => Ok(Language::English),
        "other" => Ok(Language::Other),
        _ => Err(format!("unknown language: {value}")),
    }
}
