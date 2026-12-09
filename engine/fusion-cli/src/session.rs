use std::{env, ffi::OsString, path::PathBuf};

use fusion_cli::DictionaryPack;
use fusion_core::{Engine, InputMode, Settings};
use fusion_session::{Context, Key, Modifiers, Session, needs_kana_note};

const HELP: &str = "Usage: fusion-cli session [--scheme ID] [--dict fixtures|full] KEYS...
Defaults: quanpin, fixtures.
Pass literal characters or {bs}, {esc}, {tab}, {left}, {right}, {up}, {down},
{pgup}, {pgdn}, {enter}, {space}, {ctrl+.}. Tokens can share an argument.";

pub(super) fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let args = super::pinyin::strings(args)?;
    if args == ["-h"] || args == ["--help"] {
        println!("{HELP}");
        return Ok(());
    }

    let mut scheme = "quanpin";
    let mut dictionary = "fixtures";
    let mut args = args.iter().map(String::as_str).peekable();
    while let Some(option) = args.next_if(|arg| arg.starts_with("--")) {
        match option {
            "--" => break,
            "--scheme" => scheme = args.next().ok_or("missing scheme ID")?,
            "--dict" => dictionary = args.next().ok_or("missing dictionary name")?,
            _ => return Err(format!("unknown option: {option}")),
        }
    }
    let mut events = Vec::new();
    for argument in args {
        parse_events(argument, &mut events)?;
    }
    if events.is_empty() {
        return Err("missing keys".to_owned());
    }
    let pack = match dictionary {
        "fixtures" => DictionaryPack::fixtures()?,
        "full" => {
            let home = env::var_os("FUSION_IME_HOME")
                .ok_or("set FUSION_IME_HOME with scripts/env first")?;
            DictionaryPack::load(&PathBuf::from(home).join("dict"))?
        }
        _ => return Err("expected --dict fixtures or full".into()),
    };
    let mut settings = Settings::default();
    if scheme != "quanpin" {
        settings.input_mode = InputMode::Shuangpin {
            scheme_id: scheme.to_owned(),
        };
    }
    let mut engine = Engine::new(settings);
    engine.parse_pinyin("").map_err(|error| error.to_string())?;
    engine.attach_dictionaries(pack.views());
    let mut session = Session::default();
    let mut document = String::new();
    for (key, modifiers) in events {
        let view = session.key(
            &mut engine,
            key,
            modifiers,
            Context {
                before: Some(&document),
                allow_learning: true,
            },
        );
        println!(
            "{key:?} handled={} selected={:?} remaining={:?} page={} previous={} next={} forced={:?} punctuation={:?} commit={:?}",
            view.handled,
            view.selected,
            view.remaining,
            view.page.index + 1,
            view.page.has_previous,
            view.page.has_next,
            view.forced_language,
            view.punctuation_mode,
            view.commit,
        );
        for (index, candidate) in view.candidates.iter().enumerate() {
            println!(
                "  {}. {} [{:?}] reading={:?} annotation={:?} kana_note={}",
                index + 1,
                candidate.text,
                candidate.language,
                candidate.reading,
                candidate.annotation,
                needs_kana_note(candidate),
            );
        }
        if view.handled {
            document.push_str(view.commit);
        } else {
            match key {
                Key::Character(c) => document.push(c),
                Key::Enter => document.push('\n'),
                Key::Backspace => {
                    document.pop();
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn parse_events(mut keys: &str, events: &mut Vec<(Key, Modifiers)>) -> Result<(), String> {
    while let Some(character) = keys.chars().next() {
        keys = &keys[character.len_utf8()..];
        let mut modifiers = Modifiers::default();
        let key = if character == '{'
            && let Some((name, rest)) = keys.split_once('}')
        {
            keys = rest;
            match name {
                "bs" => Key::Backspace,
                "esc" => Key::Escape,
                "enter" => Key::Enter,
                "tab" => Key::Tab,
                "left" => Key::Left,
                "right" => Key::Right,
                "up" => Key::Up,
                "down" => Key::Down,
                "pgup" => Key::PageUp,
                "pgdn" => Key::PageDown,
                "space" => Key::Character(' '),
                "ctrl+." => {
                    modifiers.control = true;
                    Key::Character('.')
                }
                _ => return Err(format!("unknown key token: {{{name}}}")),
            }
        } else {
            Key::Character(character)
        };
        events.push((key, modifiers));
    }
    Ok(())
}
