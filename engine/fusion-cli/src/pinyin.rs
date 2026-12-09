use std::ffi::OsString;

use fusion_core::{Engine, FuzzyPair, InputMode, Settings, pinyin::EdgeKind};

const HELP: &str = "Usage: fusion-cli pinyin [OPTIONS] KEYS

Options:
  --scheme ID       quanpin (default), xiaohe, weiruan, or another scheme ID
  --fuzzy PAIRS     Comma-separated groups, e.g. z-zh,an-ang
  --limit N         Maximum segmentations to print (default 10)
  --aux             Enable auxiliary-code interpretations
  --aux-guide KEY   Set the full-pinyin auxiliary guide (default [)
  -h, --help        Print help";

pub fn run(args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let args = strings(args)?;
    if args == ["--help"] || args == ["-h"] {
        println!("{HELP}");
        return Ok(());
    }
    let options = parse_options(&args, false)?;
    let engine = Engine::new(options.settings);
    let lattice = engine
        .parse_pinyin(options.keys)
        .map_err(|error| error.to_string())?;
    let paths = lattice.top_paths(options.limit);
    if paths.is_empty() && options.limit > 0 {
        println!("No segmentation.");
    }
    for (index, path) in paths.iter().enumerate() {
        print!("{}. cost={}", index + 1, path.cost);
        for edge in &path.edges {
            let suffix = match edge.kind {
                EdgeKind::Exact => "",
                EdgeKind::Fuzzy => "(fuzzy)",
                EdgeKind::Initial => "(initial)",
                EdgeKind::Incomplete => "(incomplete)",
            };
            print!(" {}{suffix}", edge.syllable);
            if let Some(code) = edge.auxiliary {
                print!("[aux={}]", code.keys);
            }
        }
        println!();
    }
    Ok(())
}

pub(super) fn strings(args: impl Iterator<Item = OsString>) -> Result<Vec<String>, String> {
    args.map(|arg| {
        arg.into_string()
            .map_err(|_| "invalid UTF-8 argument".to_owned())
    })
    .collect()
}

pub(super) struct Options<'a> {
    pub settings: Settings,
    pub limit: usize,
    pub keys: &'a str,
    pub dict: &'a str,
    pub explain: bool,
    pub context: &'a str,
}

pub(super) fn parse_options(args: &[String], allow_dict: bool) -> Result<Options<'_>, String> {
    let mut settings = Settings::default();
    let mut limit = 10;
    let mut keys = None;
    let mut dict = "fixtures";
    let mut explain = false;
    let mut context = "";
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .filter(|value| !value.starts_with("--"))
                .ok_or_else(|| format!("missing value for {arg}"))
        };
        match arg {
            "--dict" if allow_dict => dict = value()?,
            "--explain" if allow_dict => explain = true,
            "--no-autocorrect" if allow_dict => settings.autocorrect = false,
            "--context" if allow_dict => context = value()?,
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
            "--fuzzy" => {
                for name in value()?.split(',') {
                    settings.fuzzy_pairs.push(
                        FuzzyPair::from_name(name)
                            .ok_or_else(|| format!("unknown fuzzy pair: {name}"))?,
                    );
                }
            }
            "--limit" => {
                let value = value()?;
                limit = value
                    .parse()
                    .map_err(|_| format!("invalid limit: {value}"))?;
            }
            "--aux" => settings.pinyin.auxiliary.enabled = true,
            "--aux-guide" => {
                let mut chars = value()?.chars();
                settings.pinyin.auxiliary.guide =
                    chars
                        .next()
                        .filter(|_| chars.next().is_none())
                        .ok_or_else(|| "the auxiliary guide must be one character".to_owned())?;
            }
            _ if arg.starts_with('-') => return Err(format!("unknown option: {arg}")),
            _ if keys.is_some() => return Err("expected one key string".into()),
            _ => keys = Some(arg),
        }
    }

    Ok(Options {
        settings,
        limit,
        keys: keys.ok_or("missing key string")?,
        dict,
        explain,
        context,
    })
}
