use std::{collections::BTreeSet, fs, path::Path};

use fusion_core::{Candidate, CandidateSource, FuzzyPair, InputMode, Language, Settings};

const HEADER: &str = "set\tid\tscheme\tkeys\texpected\tlanguage\tcheck\tlane\tfuzzy\taux\tcontext\tforce\tfeedback_dict\tsource\tsnapshot";

#[derive(Clone, Copy, Debug, Hash)]
pub(super) enum Check {
    Top1,
    At2,
    Top3,
    Absent9,
    Once9,
    FirstMixed,
}

impl Check {
    pub(super) fn accepts(self, candidates: &[Candidate], expected: &str) -> bool {
        let rank = || rank(candidates, expected);
        match self {
            Self::Top1 => rank() == Some(1),
            Self::At2 => rank() == Some(2),
            Self::Top3 => rank().is_some_and(|rank| rank <= 3),
            Self::Absent9 => rank().is_none(),
            Self::Once9 => candidates.iter().filter(|c| c.text == expected).count() == 1,
            Self::FirstMixed => candidates.first().is_some_and(|candidate| {
                candidate.language == Language::Japanese
                    && candidate.source == CandidateSource::MixedReading
                    && candidate.text.chars().any(|c| matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヶ'))
                    && candidate.text.chars().any(|c| {
                        matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
                    })
            }),
        }
    }
}

pub(super) fn rank(candidates: &[Candidate], expected: &str) -> Option<usize> {
    candidates
        .iter()
        .position(|c| c.text == expected)
        .map(|i| i + 1)
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Group {
    pub fuzzy: Vec<String>,
    pub aux: bool,
    pub autocorrect: bool,
    pub context: String,
    pub force: String,
    pub dict: String,
}

impl Group {
    pub(super) fn settings(&self, scheme: &str) -> Settings {
        let mut settings = Settings {
            input_mode: if scheme == "quanpin" {
                InputMode::FullPinyin
            } else {
                InputMode::Shuangpin {
                    scheme_id: scheme.into(),
                }
            },
            fuzzy_pairs: self
                .fuzzy
                .iter()
                .filter_map(|name| FuzzyPair::from_name(name))
                .collect(),
            autocorrect: self.autocorrect,
            ..Settings::default()
        };
        settings.pinyin.auxiliary.enabled = self.aux;
        settings
    }
}

pub(super) struct Case {
    pub dataset: String,
    pub id: String,
    pub keys: String,
    pub expected: String,
    pub language: Option<Language>,
    pub check: Check,
    pub lane: Option<Language>,
    pub group: Group,
    pub source: String,
}

impl Case {
    pub(super) fn private(&self) -> bool {
        self.dataset == "feedback"
    }
}

pub(super) fn language(text: &str) -> Result<Option<Language>, &'static str> {
    Ok(match text {
        "" => None,
        "zh" => Some(Language::Chinese),
        "ja" => Some(Language::Japanese),
        "en" => Some(Language::English),
        "other" => Some(Language::Other),
        _ => return Err("unknown language ID"),
    })
}

fn unescape(text: &str) -> Result<String, &'static str> {
    let mut result = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(character) = chars.next() {
        result.push(if character == '\\' {
            match chars.next() {
                Some('t') => '\t',
                Some('n') => '\n',
                Some('r') => '\r',
                Some('\\') => '\\',
                _ => return Err("invalid TSV escape"),
            }
        } else {
            character
        });
    }
    Ok(result)
}

fn parse(
    line: &str,
    scheme: &str,
    dict: &str,
    recorded: bool,
    autocorrect: bool,
) -> Result<Option<Case>, &'static str> {
    let fields: Vec<_> = line.split('\t').collect();
    let [
        dataset,
        id,
        mode,
        keys,
        expected,
        label,
        check,
        lane,
        fuzzy,
        aux,
        context,
        force,
        replay_dict,
        source,
        _,
    ] = fields[..]
    else {
        return Err("expected 15 TSV fields");
    };
    if mode != "*" && mode != scheme {
        return Ok(None);
    }
    if dataset.is_empty() || id.is_empty() || keys.is_empty() || expected.is_empty() {
        return Err("set, id, keys and expected must be nonempty");
    }
    if matches!(dataset, "overall" | "chinese" | "hard")
        || !dataset
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_-".contains(&byte))
    {
        return Err("invalid or reserved set name");
    }
    if keys.len() > 128
        || !keys
            .bytes()
            .all(|byte| byte.is_ascii_alphabetic() || b"';[-".contains(&byte))
    {
        return Err("invalid input keys");
    }
    let labels_are_public = dataset != "feedback";
    if !replay_dict.is_empty()
        && (labels_are_public || !matches!(replay_dict, "full" | "fixtures" | "none"))
    {
        return Err("invalid feedback dictionary");
    }
    let mut fuzzy: Vec<_> = fuzzy
        .split(',')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    fuzzy.sort_unstable();
    if fuzzy
        .iter()
        .any(|pair| FuzzyPair::from_name(pair).is_none())
        || fuzzy.windows(2).any(|pair| pair[0] == pair[1])
    {
        return Err("invalid or duplicate fuzzy pair");
    }
    let force_language = language(force)?;
    if force_language == Some(Language::Other) {
        return Err("invalid force language");
    }
    Ok(Some(Case {
        dataset: dataset.into(),
        id: id.into(),
        keys: keys.into(),
        expected: unescape(expected)?,
        language: language(label)?,
        check: match check {
            "top1" => Check::Top1,
            "at2" => Check::At2,
            "top3" => Check::Top3,
            "absent9" => Check::Absent9,
            "once9" => Check::Once9,
            "first_mixed" => Check::FirstMixed,
            _ => return Err("unknown check"),
        },
        lane: match lane {
            "ranked" => None,
            "zh" | "ja" | "en" => language(lane)?,
            _ => return Err("unknown candidate lane"),
        },
        group: Group {
            fuzzy,
            autocorrect,
            aux: match aux {
                "0" => false,
                "1" => true,
                _ => return Err("aux must be 0 or 1"),
            },
            context: unescape(context)?,
            force: force.into(),
            dict: if recorded && !replay_dict.is_empty() {
                replay_dict
            } else {
                dict
            }
            .into(),
        },
        source: unescape(source)?,
    }))
}

pub(super) fn load(
    path: &Path,
    scheme: &str,
    dict: &str,
    recorded: bool,
) -> Result<(Vec<Case>, bool), String> {
    let files = if path.is_dir() {
        let mut files = Vec::new();
        for entry in fs::read_dir(path).map_err(|err| super::path_error(path, err))? {
            let entry = entry.map_err(|err| super::path_error(path, err))?;
            if entry.path().extension().is_some_and(|ext| ext == "tsv") && entry.path().is_file() {
                files.push(entry.path());
            }
        }
        files.sort_unstable();
        files
    } else {
        vec![path.to_path_buf()]
    };
    if files.is_empty() {
        return Err(super::path_error(path, "no TSV files"));
    }
    let mut result = Vec::new();
    let mut identities = BTreeSet::new();
    let mut feedback_file = false;
    for file in files {
        feedback_file |= file.file_name().is_some_and(|name| name == "feedback.tsv");
        let content = fs::read_to_string(&file).map_err(|err| super::path_error(&file, err))?;
        let mut lines = content.lines();
        let has_autocorrect = match lines.next() {
            Some(HEADER) => false,
            Some(header) if header.strip_suffix("\tautocorrect") == Some(HEADER) => true,
            _ => return Err(super::path_error(&file, "unexpected evaluation TSV header")),
        };
        for (index, line) in lines.enumerate() {
            let error =
                |message| super::path_error(&file, format!("line {}: {message}", index + 2));
            if line.is_empty() {
                continue;
            }
            let (line, autocorrect) = if has_autocorrect {
                match line.rsplit_once('\t') {
                    Some((line, "0")) => (line, false),
                    Some((line, "1")) => (line, true),
                    _ => return Err(error("autocorrect must be 0 or 1")),
                }
            } else {
                (line, true)
            };
            if let Some(case) = parse(line, scheme, dict, recorded, autocorrect).map_err(error)? {
                if !identities.insert((case.dataset.clone(), case.id.clone())) {
                    return Err(error("duplicate case ID for this set and scheme"));
                }
                result.push(case);
            }
        }
    }
    Ok((result, feedback_file))
}
