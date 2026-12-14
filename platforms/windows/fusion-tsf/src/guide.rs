pub const TITLE: &str = "使用指南";
pub const MENU_LABEL: &str = "使用指南…";
pub const FIRST_USE_HINT: &str = "组字时按 Tab 切换中日英 · 菜单里有使用指南";
#[cfg(windows)]
pub const TRY_LABEL: &str = "试一试";

pub fn intro(scheme: &str) -> String {
    let name = crate::menu::schemes()
        .iter()
        .find(|entry| entry.id == scheme)
        .map_or(scheme, |entry| entry.name);
    format!("常用按键和用法，例子按当前方案「{name}」显示")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyName {
    Space,
    One,
    Nine,
    Enter,
    Backspace,
    Esc,
    Tab,
    Shift,
    Left,
    Right,
    PageUp,
    PageDown,
    Less,
    Greater,
    Minus,
    Equal,
    Ctrl,
    Period,
    LeftBracket,
}

impl KeyName {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Space => "空格",
            Self::One => "1",
            Self::Nine => "9",
            Self::Enter => "Enter",
            Self::Backspace => "Backspace",
            Self::Esc => "Esc",
            Self::Tab => "Tab",
            Self::Shift => "Shift",
            Self::Left => "←",
            Self::Right => "→",
            Self::PageUp => "PageUp",
            Self::PageDown => "PageDown",
            Self::Less => "<",
            Self::Greater => ">",
            Self::Minus => "-",
            Self::Equal => "=",
            Self::Ctrl => "Ctrl",
            Self::Period => ".",
            Self::LeftBracket => "[",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Key(KeyName),
    Text(&'static str),
    Join(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub trigger: &'static [Token],
    pub description: &'static str,
    pub note: Option<&'static str>,
}

const fn entry(trigger: &'static [Token], description: &'static str) -> Entry {
    Entry {
        trigger,
        description,
        note: None,
    }
}

impl Entry {
    const fn note(self, note: &'static str) -> Self {
        Self {
            note: Some(note),
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Example {
    pub keys: &'static str,
    pub candidate: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Examples {
    None,
    Typing,
    MixedJapanese,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Group {
    pub title: &'static str,
    pub entries: &'static [Entry],
    pub footnotes: &'static [&'static str],
    examples: Examples,
}

impl Group {
    pub fn examples(self, scheme: &str) -> impl Iterator<Item = Example> {
        let examples = match self.examples {
            Examples::Typing => [
                example(scheme, ["nihao", "nihc", "nihk"], "你好"),
                Some(Example {
                    keys: "sakura",
                    candidate: "桜",
                }),
            ],
            Examples::MixedJapanese => [
                example(scheme, ["jianniau", "jmniau", "jmniau"], "間に合う"),
                None,
            ],
            Examples::None => [None, None],
        };
        examples.into_iter().flatten()
    }
}

fn example(scheme: &str, keys: [&'static str; 3], candidate: &'static str) -> Option<Example> {
    let index = match scheme {
        "quanpin" => 0,
        "xiaohe" => 1,
        "weiruan" => 2,
        _ => return None,
    };
    Some(Example {
        keys: keys[index],
        candidate,
    })
}

use KeyName::*;
use Token::{Join, Key, Text};

pub const START: Group = Group {
    title: "开始打字",
    entries: &[
        entry(&[Text("打字母")], "开始或继续组字"),
        entry(&[Key(Space)], "选当前页第一个候选"),
        entry(
            &[
                Key(One),
                Join("～"),
                Key(Nine),
                Join("或"),
                Text("鼠标点击"),
            ],
            "选对应候选",
        ),
        entry(&[Key(Enter)], "原样上屏未选的字母，保留大小写"),
        entry(&[Key(Backspace)], "删掉最后一个键"),
        entry(&[Key(Esc)], "清空这次组字"),
    ],
    footnotes: &[],
    examples: Examples::Typing,
};

pub const LANGUAGES: Group = Group {
    title: "切换语言",
    entries: &[
        entry(
            &[Text("组字时按"), Key(Tab)],
            "从自动识别切到中文，再循环切换中、日、英。",
        )
        .note("跳过关闭或没有候选的语言。"),
        entry(&[Text("单按"), Key(Shift)], "在融合输入和英文直输间切换。")
            .note("可在「设置 → 输入」调整。"),
    ],
    footnotes: &[],
    examples: Examples::None,
};

pub const PAGING: Group = Group {
    title: "候选翻页",
    entries: &[
        entry(
            &[
                Key(Left),
                Join("/"),
                Key(PageUp),
                Join("/"),
                Key(Less),
                Join("/"),
                Key(Minus),
            ],
            "上一页",
        ),
        entry(
            &[
                Key(Right),
                Join("/"),
                Key(PageDown),
                Join("/"),
                Key(Greater),
                Join("/"),
                Key(Equal),
            ],
            "下一页",
        ),
    ],
    footnotes: &[
        "< 和 > 是《》键，分别按 Shift + 逗号、Shift + 句号。",
        "第一页的减号仍可输入日语长音。右上角显示页码。",
        "「设置 → 输入」可开关。PageUp、PageDown 始终可用。",
    ],
    examples: Examples::None,
};

pub const PUNCTUATION: Group = Group {
    title: "标点",
    entries: &[
        entry(&[Text("打标点")], "中文、日语句子用全角，英文句子用半角。")
            .note("按整句话的语言决定。"),
        entry(
            &[Key(Ctrl), Join("+"), Key(Period)],
            "在「跟着语言」和「总是全角」之间切换",
        ),
        entry(&[Text("快速连按逗号")], "「，」「、」「,」依次循环"),
        entry(&[Text("快速连按句号、问号等")], "全角、半角互换。")
            .note("可在「设置 → 输入」调整。"),
    ],
    footnotes: &[],
    examples: Examples::None,
};

pub const PARTIAL: Group = Group {
    title: "分步选字",
    entries: &[
        entry(&[Text("选中前半段")], "剩下的字母继续出候选"),
        entry(&[Key(Backspace)], "撤销上一步选择。").note("如果有新打的键，先删新键。"),
    ],
    footnotes: &[],
    examples: Examples::None,
};

pub const JAPANESE: Group = Group {
    title: "用拼音打日语汉字",
    entries: &[
        entry(&[Text("汉字按中文读音打，假名按罗马字打")], "出日语候选。")
            .note("在菜单「语言 → 日语」开启。"),
    ],
    footnotes: &[],
    examples: Examples::MixedJapanese,
};

pub const AUXILIARY: Group = Group {
    title: "辅助码",
    entries: &[entry(
        &[
            Text("双拼直打形码，全拼先按"),
            Key(LeftBracket),
            Text("再打"),
        ],
        "打完末字音节后加形码，匹配的字排前面。",
    )
    .note("在「设置 → 输入 → 辅助码」开启。")],
    footnotes: &[],
    examples: Examples::None,
};

pub const PRIVACY: Group = Group {
    title: "无痕模式和撤销学习",
    entries: &[
        entry(&[Text("打开菜单「无痕模式」")], "暂停学习选词"),
        entry(
            &[
                Text("有候选时按"),
                Key(Ctrl),
                Join("+"),
                Key(Shift),
                Join("+"),
                Key(One),
                Join("～"),
                Key(Nine),
            ],
            "撤销对应候选的学习记录",
        ),
    ],
    footnotes: &[],
    examples: Examples::None,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Config;
    use crate::settings_form::{Page, Row};
    use crate::state::{Change, Key as Input, State};
    use fusion_cli::DictionaryPack;
    use fusion_core::{Engine, Language};

    #[test]
    fn guide_uses_current_scheme_and_covers_each_scenario() {
        assert_eq!(Page::Guide.title(), TITLE);
        assert_eq!(Page::ALL[Page::ALL.len() - 2], Page::Guide);
        assert_eq!(Page::Guide.rows().len(), 8);
        for (scheme, chinese, mixed) in [
            ("quanpin", "nihao", "jianniau"),
            ("xiaohe", "nihc", "jmniau"),
            ("weiruan", "nihk", "jmniau"),
        ] {
            let config: Config =
                serde_json::from_value(serde_json::json!({ "scheme": scheme })).unwrap();
            for (group, expected) in [(START, chinese), (JAPANESE, mixed)] {
                assert!(
                    group
                        .examples(config.scheme())
                        .any(|example| example.keys == expected)
                );
            }
        }
        for scheme in crate::menu::schemes() {
            assert!(intro(scheme.id).contains(&format!("「{}」", scheme.name)));
        }
        assert_eq!(START.examples("ziranma").next().unwrap().keys, "sakura");
        assert_eq!(JAPANESE.examples("ziranma").count(), 0);
        assert!(FIRST_USE_HINT.contains("Tab") && FIRST_USE_HINT.contains(TITLE));
    }

    #[test]
    fn guide_entries_have_the_documented_keys_and_descriptions() {
        let expected: &[&[KeyName]] = &[
            &[],
            &[Space],
            &[One, Nine],
            &[Enter],
            &[Backspace],
            &[Esc],
            &[Tab],
            &[Shift],
            &[Left, PageUp, Less, Minus],
            &[Right, PageDown, Greater, Equal],
            &[],
            &[Ctrl, Period],
            &[],
            &[],
            &[],
            &[Backspace],
            &[],
            &[LeftBracket],
            &[],
            &[Ctrl, Shift, One, Nine],
        ];
        let mut entries = Vec::new();
        for row in Page::Guide.rows() {
            let Row::Guide(group) = row else {
                panic!("expected a guide group")
            };
            assert!(!group.title.trim().is_empty());
            assert!(!group.entries.is_empty());
            assert!(group.footnotes.iter().all(|text| !text.trim().is_empty()));
            entries.extend_from_slice(group.entries);
        }
        assert_eq!(entries.len(), expected.len());
        for (entry, expected_keys) in entries.into_iter().zip(expected) {
            assert!(!entry.trigger.is_empty());
            assert!(!entry.description.trim().is_empty());
            assert!(entry.note.is_none_or(|text| !text.trim().is_empty()));
            let keys: Vec<_> = entry
                .trigger
                .iter()
                .filter_map(|token| match *token {
                    Key(key) => {
                        assert!(
                            [
                                "空格",
                                "1",
                                "9",
                                "Enter",
                                "Backspace",
                                "Esc",
                                "Tab",
                                "Shift",
                                "←",
                                "→",
                                "PageUp",
                                "PageDown",
                                "<",
                                ">",
                                "-",
                                "=",
                                "Ctrl",
                                ".",
                                "["
                            ]
                            .contains(&key.label())
                        );
                        Some(key)
                    }
                    Text(text) => {
                        assert!(!text.trim().is_empty());
                        None
                    }
                    Join(symbol) => {
                        assert!(["/", "或", "+", "～"].contains(&symbol));
                        None
                    }
                })
                .collect();
            assert_eq!(&keys, expected_keys);
        }
    }

    #[test]
    fn guide_paging_entries_change_the_candidate_page() {
        let pack = DictionaryPack::fixtures().unwrap();
        let config: Config =
            serde_json::from_value(serde_json::json!({"scheme": "xiaohe"})).unwrap();
        let mut engine = Engine::new(config.engine_settings());
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        for c in "jpgz".chars() {
            assert!(matches!(
                state.apply(Input::Character(c), &mut engine, ""),
                Change::Preedit
            ));
        }
        let mut second = state.clone();
        assert!(matches!(
            second.apply(Input::NextPage, &mut engine, ""),
            Change::Candidates
        ));
        for (entry, start, target) in [
            (&PAGING.entries[0], &second, 0),
            (&PAGING.entries[1], &state, 1),
        ] {
            for token in entry.trigger {
                let Key(key) = *token else { continue };
                let input = match key {
                    Left => Input::Left,
                    Right => Input::Right,
                    PageUp => Input::PreviousPage,
                    PageDown => Input::NextPage,
                    Less | Greater | Minus | Equal => {
                        Input::Character(key.label().chars().next().unwrap())
                    }
                    _ => panic!("unexpected paging key: {key:?}"),
                };
                let mut attempt = start.clone();
                assert!(matches!(
                    attempt.apply(input, &mut engine, ""),
                    Change::Candidates
                ));
                assert_eq!(attempt.page().index, target);
                assert_eq!(attempt.preedit, "jpgz");
            }
        }
    }

    #[test]
    #[ignore = "requires the full dictionary under FUSION_IME_HOME/dict"]
    fn guide_examples_use_the_full_dictionary() {
        let root = std::path::PathBuf::from(
            std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1"),
        );
        let pack = DictionaryPack::load(&root.join("dict")).unwrap();
        for scheme in ["quanpin", "xiaohe", "weiruan"] {
            let config: Config =
                serde_json::from_value(serde_json::json!({ "scheme": scheme })).unwrap();
            let mut engine = Engine::new(config.engine_settings());
            engine.attach_dictionaries(pack.views());
            for row in Page::Guide.rows() {
                let Row::Guide(group) = row else {
                    panic!("expected readable guide content");
                };
                for example in group.examples(config.scheme()) {
                    let mut state = State::default();
                    for c in example.keys.chars() {
                        assert!(matches!(
                            state.apply(Input::Character(c), &mut engine, ""),
                            Change::Preedit
                        ));
                    }
                    let language = if example.candidate == "你好" {
                        Language::Chinese
                    } else {
                        Language::Japanese
                    };
                    let index = state
                        .candidates()
                        .iter()
                        .position(|candidate| {
                            candidate.text == example.candidate && candidate.language == language
                        })
                        .unwrap_or_else(|| {
                            panic!("{scheme} {example:?}: {:?}", state.candidates())
                        });
                    let result = state.apply(
                        Input::Character(char::from(b'1' + index as u8)),
                        &mut engine,
                        "",
                    );
                    assert!(
                        matches!(result, Change::Commit { ref text, .. } if text == example.candidate),
                        "{result:?}"
                    );
                    println!("{scheme}: {example:?}, candidate {}", index + 1);
                }
            }
        }
    }
}
