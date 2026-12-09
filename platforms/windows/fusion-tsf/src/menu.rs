use std::sync::OnceLock;

use fusion_core::pinyin::validate_settings;
use fusion_core::ranking::MemoryErrorCode;
use fusion_core::{InputMode, Settings};
use serde::Deserialize;

use crate::settings::{Config, Edit};

pub(crate) mod flyout;

const MODES: &str = "输入模式";
const LANGUAGES: &str = "语言";
const SCHEMES_LABEL: &str = "拼音方案";
const DICTIONARY: &str = "词库";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Edit(Edit),
    InputMode(bool),
    OpenSettingsWindow,
    OpenUsageGuide,
    ExportMemory,
    ImportMemory,
    ClearMemory,
    RetryMemory,
    About,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    None,
    Check,
    Disabled,
    DisabledCheck,
    Radio,
}

pub enum Item {
    Submenu(&'static str, Vec<Item>),
    Command {
        id: u32,
        text: &'static str,
        mark: Mark,
    },
    Separator,
    Status(String),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    pub id: u32,
    pub text: &'a str,
    pub checked: bool,
    pub radio: bool,
    pub disabled: bool,
}

pub enum MenuItem<'a> {
    Entry(Entry<'a>),
    Submenu(&'a str, &'a [Item]),
    Separator,
}

impl Item {
    pub fn presentation(&self) -> MenuItem<'_> {
        let (id, text, mark) = match self {
            Self::Command { id, text, mark } => (*id, *text, *mark),
            Self::Status(text) => (0, text.as_str(), Mark::Disabled),
            Self::Submenu(text, children) => return MenuItem::Submenu(text, children),
            Self::Separator => return MenuItem::Separator,
        };
        MenuItem::Entry(Entry {
            id,
            text,
            checked: matches!(mark, Mark::Check | Mark::DisabledCheck | Mark::Radio),
            radio: mark == Mark::Radio,
            disabled: matches!(mark, Mark::Disabled | Mark::DisabledCheck),
        })
    }
}

#[test]
fn presentation_preserves_labels_ids_marks_and_nesting() {
    let marks = [
        (Mark::None, false, false, false),
        (Mark::Check, true, false, false),
        (Mark::Radio, true, true, false),
        (Mark::Disabled, false, false, true),
        (Mark::DisabledCheck, true, false, true),
    ];
    let commands = marks
        .iter()
        .map(|&(mark, _, _, _)| Item::Command {
            id: 17,
            text: "选项",
            mark,
        })
        .collect();
    let root = Item::Submenu(
        "拼音方案",
        vec![
            Item::Separator,
            Item::Status("词库状态".into()),
            Item::Submenu("更多方案", commands),
        ],
    );
    let MenuItem::Submenu("拼音方案", [separator, status, nested]) = root.presentation() else {
        panic!("top-level submenu");
    };
    assert!(matches!(separator.presentation(), MenuItem::Separator));
    assert!(matches!(
        status.presentation(),
        MenuItem::Entry(Entry {
            id: 0,
            text: "词库状态",
            checked: false,
            radio: false,
            disabled: true,
        })
    ));
    let MenuItem::Submenu("更多方案", entries) = nested.presentation() else {
        panic!("nested submenu");
    };
    for (item, (_, checked, radio, disabled)) in entries.iter().zip(marks) {
        let MenuItem::Entry(entry) = item.presentation() else {
            panic!("menu entry")
        };
        assert_eq!(
            entry,
            Entry {
                id: 17,
                text: "选项",
                checked,
                radio,
                disabled
            }
        );
    }
}

#[derive(Deserialize)]
#[serde(bound(deserialize = "'de: 'static"))]
struct SchemeList {
    schemes: Vec<Scheme>,
}

#[derive(Deserialize)]
pub(crate) struct Scheme {
    pub id: &'static str,
    pub name: &'static str,
}

pub(crate) fn schemes() -> &'static [Scheme] {
    static SCHEMES: OnceLock<Vec<Scheme>> = OnceLock::new();
    SCHEMES.get_or_init(|| {
        // The core's catalog is private. Read its source data and use its public validator.
        let mut list: SchemeList =
            serde_json::from_str(include_str!("../../../../data/shuangpin_schemes.json"))
                .expect("valid embedded shuangpin catalog");
        list.schemes.retain(|scheme| {
            validate_settings(&Settings {
                input_mode: InputMode::Shuangpin {
                    scheme_id: scheme.id.into(),
                },
                ..Settings::default()
            })
            .is_ok()
        });
        list.schemes.sort_by_key(|scheme| match scheme.id {
            "xiaohe" => 0,
            "weiruan" => 1,
            _ => 2,
        });
        list.schemes.insert(
            0,
            Scheme {
                id: "quanpin",
                name: "全拼",
            },
        );
        list.schemes
    })
}

#[derive(Default)]
pub struct Menu {
    pub items: Vec<Item>,
    scheme: &'static str,
    actions: Vec<Action>,
}

impl Menu {
    pub fn new(config: &Config, memory_error: Option<MemoryErrorCode>, english_mode: bool) -> Self {
        let mut menu = Self {
            scheme: schemes()
                .iter()
                .find(|scheme| scheme.id == config.scheme())
                .map_or("全拼", |scheme| scheme.name),
            ..Self::default()
        };
        let mode = vec![
            menu.command("融合输入", radio(!english_mode), Action::InputMode(false)),
            menu.command("英文直输", radio(english_mode), Action::InputMode(true)),
        ];
        let languages = vec![
            Item::Command {
                id: 0,
                text: "中文",
                mark: Mark::DisabledCheck,
            },
            menu.command(
                "日语",
                check(config.keys.japanese),
                Action::Edit(Edit::ToggleJapanese),
            ),
            menu.command(
                "英文",
                check(config.keys.english),
                Action::Edit(Edit::ToggleEnglish),
            ),
        ];
        let mut primary: Vec<_> = schemes()
            .iter()
            .filter(|scheme| matches!(scheme.id, "quanpin" | "xiaohe" | "weiruan"))
            .map(|scheme| {
                menu.command(
                    scheme.name,
                    radio(scheme.id == config.scheme()),
                    Action::Edit(Edit::Scheme(scheme.id)),
                )
            })
            .collect();
        primary.extend([
            Item::Separator,
            menu.command("更多方案…", Mark::None, Action::OpenSettingsWindow),
        ]);
        let memory = if config.keys.incognito {
            Mark::Disabled
        } else {
            Mark::None
        };
        let dictionary = vec![
            menu.command("导出词库…", memory, Action::ExportMemory),
            menu.command("导入词库…", memory, Action::ImportMemory),
            Item::Separator,
            menu.command("清除学习记录…", memory, Action::ClearMemory),
        ];
        if let Some(error) = memory_error {
            let retry = menu.command("重试", Mark::None, Action::RetryMemory);
            menu.items.extend([
                Item::Status(format!("学习记录没能保存：{}", memory_reason(error))),
                retry,
            ]);
        }
        let items = [
            Item::Submenu(MODES, mode),
            Item::Submenu(LANGUAGES, languages),
            Item::Separator,
            Item::Submenu(SCHEMES_LABEL, primary),
            menu.command(
                "自动纠错",
                check(config.autocorrect()),
                Action::Edit(Edit::ToggleAutocorrect),
            ),
            menu.command(
                "无痕模式",
                check(config.keys.incognito),
                Action::Edit(Edit::ToggleIncognito),
            ),
            Item::Separator,
            Item::Submenu(DICTIONARY, dictionary),
            Item::Separator,
            menu.command("设置…", Mark::None, Action::OpenSettingsWindow),
            menu.command(crate::guide::MENU_LABEL, Mark::None, Action::OpenUsageGuide),
            menu.command("关于", Mark::None, Action::About),
        ];
        menu.items.extend(items);
        menu
    }

    fn command(&mut self, text: &'static str, mark: Mark, action: Action) -> Item {
        self.actions.push(action);
        Item::Command {
            id: self.actions.len() as u32,
            text,
            mark,
        }
    }

    pub fn action(&self, id: u32) -> Option<Action> {
        self.actions.get(id.checked_sub(1)? as usize).copied()
    }
}

pub fn memory_reason(error: MemoryErrorCode) -> &'static str {
    use MemoryErrorCode as Code;
    match error {
        Code::NotFound => "文件或目录不存在",
        Code::PermissionDenied => "没有访问权限或文件为只读",
        Code::InvalidHeader => "词库文件的表头或版本不受支持",
        Code::InvalidRow => "词库记录格式不正确",
        Code::LimitExceeded => "超出词库大小或条数上限",
        Code::Incognito => "无痕模式下无法执行此操作",
        Code::InvalidPath => "文件路径无效或为词库保留路径",
        Code::LockTimeout => "等待词库文件锁超时",
        Code::StorageFull => "磁盘空间或配额不足",
        Code::FileBusy => "文件正被占用",
        Code::InvalidJournal => "学习记录文件损坏或格式无效",
        Code::Io => "文件读写失败",
    }
}

fn check(enabled: bool) -> Mark {
    if enabled { Mark::Check } else { Mark::None }
}

fn radio(selected: bool) -> Mark {
    if selected { Mark::Radio } else { Mark::None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::tests::Scratch;

    #[test]
    fn quick_menu_persists_shared_settings_and_contains_only_common_actions() {
        let scratch = Scratch::new();
        let mut store = scratch.store();
        let mut reader = scratch.store();
        store.save(Edit::Scheme("ziranma")).unwrap();

        for switched in [false, true] {
            reader.refresh().unwrap();
            assert_eq!(reader.current().0, store.current().0);
            let menu = Menu::new(store.current().0, None, switched);
            assert_eq!(
                menu.scheme,
                schemes().iter().find(|s| s.id == "ziranma").unwrap().name
            );
            let [
                Item::Submenu(MODES, modes),
                Item::Submenu(LANGUAGES, languages),
                Item::Separator,
                Item::Submenu(SCHEMES_LABEL, schemes),
                correction,
                incognito,
                Item::Separator,
                Item::Submenu(DICTIONARY, dictionary),
                Item::Separator,
                settings,
                guide,
                about,
            ] = menu.items.as_slice()
            else {
                panic!("quick menu order")
            };
            assert_eq!(menu.action(0), None);
            assert_eq!(menu.action(u32::MAX), None);
            let check_entry = |item: &Item, text, mark, action| {
                assert!(
                    matches!(item, Item::Command { id, text: label, mark: actual }
                    if *label == text && *actual == mark && menu.action(*id) == action)
                );
            };
            check_entry(
                &modes[0],
                "融合输入",
                radio(!switched),
                Some(Action::InputMode(false)),
            );
            check_entry(
                &modes[1],
                "英文直输",
                radio(switched),
                Some(Action::InputMode(true)),
            );
            check_entry(&languages[0], "中文", Mark::DisabledCheck, None);
            check_entry(
                &languages[1],
                "日语",
                check(!switched),
                Some(Action::Edit(Edit::ToggleJapanese)),
            );
            check_entry(
                &languages[2],
                "英文",
                check(!switched),
                Some(Action::Edit(Edit::ToggleEnglish)),
            );
            check_entry(
                correction,
                "自动纠错",
                check(!switched),
                Some(Action::Edit(Edit::ToggleAutocorrect)),
            );
            check_entry(
                incognito,
                "无痕模式",
                check(switched),
                Some(Action::Edit(Edit::ToggleIncognito)),
            );
            check_entry(
                settings,
                "设置…",
                Mark::None,
                Some(Action::OpenSettingsWindow),
            );
            check_entry(guide, "使用指南…", Mark::None, Some(Action::OpenUsageGuide));
            check_entry(about, "关于", Mark::None, Some(Action::About));
            assert_eq!(schemes.len(), 5);
            for (item, (label, id)) in schemes.iter().zip([
                ("全拼", "quanpin"),
                ("小鹤双拼", "xiaohe"),
                ("微软双拼", "weiruan"),
            ]) {
                check_entry(
                    item,
                    label,
                    Mark::None,
                    Some(Action::Edit(Edit::Scheme(id))),
                );
            }
            assert!(matches!(schemes[3], Item::Separator));
            check_entry(
                &schemes[4],
                "更多方案…",
                Mark::None,
                Some(Action::OpenSettingsWindow),
            );
            let memory = if switched { Mark::Disabled } else { Mark::None };
            check_entry(
                &dictionary[0],
                "导出词库…",
                memory,
                Some(Action::ExportMemory),
            );
            check_entry(
                &dictionary[1],
                "导入词库…",
                memory,
                Some(Action::ImportMemory),
            );
            assert!(matches!(dictionary[2], Item::Separator));
            check_entry(
                &dictionary[3],
                "清除学习记录…",
                memory,
                Some(Action::ClearMemory),
            );
            for item in [&languages[1], &languages[2], correction, incognito] {
                let Item::Command { id, .. } = item else {
                    panic!("expected command")
                };
                let Some(Action::Edit(edit)) = menu.action(*id) else {
                    panic!("expected edit")
                };
                store.save(edit).unwrap();
            }
        }
    }
}

#[test]
fn memory_error_adds_a_status_line_and_retry() {
    let scratch = crate::settings::tests::Scratch::new();
    let store = scratch.store();
    let config = store.current().0;
    let failed = Menu::new(config, Some(MemoryErrorCode::LockTimeout), false);
    let status = failed
        .items
        .iter()
        .position(|item| matches!(item, Item::Status(_)))
        .expect("memory status line");
    let Item::Status(text) = &failed.items[status] else {
        unreachable!()
    };
    assert_eq!(text, "学习记录没能保存：等待词库文件锁超时");
    assert!(matches!(&failed.items[status + 1],
        Item::Command { id, text, .. } if *text == "重试"
            && failed.action(*id) == Some(Action::RetryMemory)));

    let healthy = Menu::new(config, None, false);
    assert!(
        !healthy
            .items
            .iter()
            .any(|item| matches!(item, Item::Status(_) | Item::Command { text: "重试", .. }))
    );
}
