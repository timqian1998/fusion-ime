use crate::settings::Config;

pub const TITLE: &str = "使用指南";
pub const MENU_LABEL: &str = "使用指南…";
pub const FIRST_USE_HINT: &str = "组字时按 Tab 切换中日英 · 菜单里有使用指南";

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
    lines: &'static [&'static str],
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

    pub fn body(self, config: &Config) -> String {
        let mut lines = self.lines.join("\n");
        for Example { keys, candidate } in self.examples(config.scheme()) {
            lines.push_str(&format!("\n试一试  {keys} → {candidate}"));
        }
        lines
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

pub const START: Group = Group {
    title: "开始打字",
    lines: &[
        "字母 → 开始或继续组字",
        "空格 → 选当前页第一个候选",
        "数字键 1～9 或鼠标点击 → 选对应候选",
        "Enter → 原样上屏未选的字母，保留大小写",
        "Backspace → 删掉最后一个键",
        "Esc → 清空这次组字",
    ],
    examples: Examples::Typing,
};

pub const LANGUAGES: Group = Group {
    title: "切换语言",
    lines: &[
        "组字时按 Tab → 从自动识别切到中文，再按中文 → 日语 → 英文循环，跳过关闭或没有候选的语言",
        "单按 Shift → 在融合输入和英文直输间切换，可在「设置 → 输入」调整",
    ],
    examples: Examples::None,
};

pub const PAGING: Group = Group {
    title: "候选翻页",
    lines: &[
        "← / PageUp / < → 上一页",
        "→ / PageDown / > → 下一页",
        "< 和 > 是《》键，分别按 Shift+逗号、Shift+句号",
        "有多页时，候选窗右上角显示页码",
    ],
    examples: Examples::None,
};

pub const PUNCTUATION: Group = Group {
    title: "标点",
    lines: &[
        "打标点 → 默认用全角，数字分隔符和英文直输用半角",
        "Ctrl+. → 在「总是全角」和「跟着语言」之间切换",
        "快速连按逗号 → 「，」「、」「,」依次循环",
        "快速连按句号、问号等 → 全角、半角互换，可在「设置 → 输入」调整",
    ],
    examples: Examples::None,
};

pub const PARTIAL: Group = Group {
    title: "分步选字",
    lines: &[
        "选中前半段 → 剩下的字母继续出候选",
        "Backspace → 撤销上一步选择，如果有新打的键，先删新键",
    ],
    examples: Examples::None,
};

pub const JAPANESE: Group = Group {
    title: "用拼音打日语汉字",
    lines: &["汉字按中文读音打，假名按罗马字打 → 出日语候选，在菜单「语言 → 日语」开启"],
    examples: Examples::MixedJapanese,
};

pub const AUXILIARY: Group = Group {
    title: "辅助码",
    lines: &[
        "打完末字音节，双拼直接打形码，全拼先按 [ 再打形码 → 匹配的字排前面，在「设置 → 输入 → 辅助码」开启",
    ],
    examples: Examples::None,
};

pub const PRIVACY: Group = Group {
    title: "无痕模式和撤销学习",
    lines: &[
        "打开菜单「无痕模式」 → 暂停学习选词",
        "有候选时按 Ctrl+Shift+1～9 → 撤销对应候选的学习记录",
    ],
    examples: Examples::None,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_form::{Page, Row};
    use crate::state::{Change, Key, State};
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
                assert!(group.body(&config).contains(expected));
            }
        }
        assert!(FIRST_USE_HINT.contains("Tab") && FIRST_USE_HINT.contains(TITLE));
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
                            state.apply(Key::Character(c), &mut engine, ""),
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
                        Key::Character(char::from(b'1' + index as u8)),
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
