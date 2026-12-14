use fusion_core::auxiliary::Scheme;

use crate::guide::{self, Group};
use crate::menu::schemes;
use crate::settings::{CandidateSize, Config, Edit, FUZZY_GROUPS, PunctuationSetting, ShiftToggle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dropdown {
    Scheme,
    Auxiliary,
    CandidateSize,
    Punctuation,
    Shift,
}

impl Dropdown {
    pub fn choice(self, index: usize) -> Option<(&'static str, Edit)> {
        Some(match self {
            Self::Scheme => {
                let scheme = schemes().get(index)?;
                (scheme.name, Edit::Scheme(scheme.id))
            }
            Self::Auxiliary => {
                let &(label, scheme) = [
                    ("关", None),
                    ("部首（内置）", Some(Scheme::Radical)),
                    ("小鹤形", Some(Scheme::Xiaohe)),
                ]
                .get(index)?;
                (label, Edit::Aux(scheme))
            }
            Self::CandidateSize => {
                let &(size, label) = CandidateSize::CHOICES.get(index)?;
                (label, Edit::CandidateSize(size))
            }
            Self::Punctuation => {
                let &(mode, label) = PunctuationSetting::CHOICES.get(index)?;
                (label, Edit::Punctuation(mode))
            }
            Self::Shift => {
                let &(mode, label) = ShiftToggle::CHOICES.get(index)?;
                (label, Edit::ShiftToggle(mode))
            }
        })
    }

    pub fn choices(self) -> impl Iterator<Item = (&'static str, Edit)> {
        (0..).map_while(move |index| self.choice(index))
    }

    pub fn selection(self, config: &Config) -> usize {
        self.choices()
            .position(|(_, edit)| match edit {
                Edit::Scheme(id) => id == config.scheme(),
                Edit::Aux(scheme) => scheme == config.auxiliary_scheme(),
                Edit::CandidateSize(size) => size == config.candidate_size,
                Edit::Punctuation(mode) => mode == config.punctuation,
                Edit::ShiftToggle(mode) => mode == config.keys.shift_toggle,
                _ => unreachable!("only dropdown edits appear in choices"),
            })
            .unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Japanese,
    English,
    Autocorrect,
    Incognito,
    ShapeCodes,
    PunctuationRepeat,
    PagingArrows,
    PagingMinusEqual,
    PagingBrackets,
    Fuzzy(usize),
}

impl Check {
    pub fn checked(self, config: &Config) -> bool {
        match self {
            Self::Japanese => config.keys.japanese,
            Self::English => config.keys.english,
            Self::Autocorrect => config.autocorrect(),
            Self::Incognito => config.keys.incognito,
            Self::ShapeCodes => config.show_shape_codes,
            Self::PunctuationRepeat => config.keys.punctuation_repeat,
            Self::PagingArrows => config.keys.paging_arrows,
            Self::PagingMinusEqual => config.keys.paging_minus_equal,
            Self::PagingBrackets => config.keys.paging_brackets,
            Self::Fuzzy(index) => FUZZY_GROUPS
                .get(index)
                .is_some_and(|group| config.fuzzy_enabled(group)),
        }
    }

    pub fn enabled(self, config: &Config) -> bool {
        self != Self::ShapeCodes || config.aux
    }

    pub fn edit(self, checked: bool, config: &Config) -> Option<Edit> {
        if !self.enabled(config) || self.checked(config) == checked {
            return None;
        }
        Some(match self {
            Self::Japanese => Edit::ToggleJapanese,
            Self::English => Edit::ToggleEnglish,
            Self::Autocorrect => Edit::ToggleAutocorrect,
            Self::Incognito => Edit::ToggleIncognito,
            Self::ShapeCodes => Edit::ToggleShapeCodes,
            Self::PunctuationRepeat => Edit::TogglePunctuationRepeat,
            Self::PagingArrows => Edit::TogglePagingArrows,
            Self::PagingMinusEqual => Edit::TogglePagingMinusEqual,
            Self::PagingBrackets => Edit::TogglePagingBrackets,
            Self::Fuzzy(index) => Edit::ToggleFuzzy(FUZZY_GROUPS.get(index)?),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Input,
    Candidates,
    Fuzzy,
    Privacy,
    Guide,
    About,
}

impl Page {
    pub const ALL: [Self; 6] = [
        Self::Input,
        Self::Candidates,
        Self::Fuzzy,
        Self::Privacy,
        Self::Guide,
        Self::About,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Input => "输入",
            Self::Candidates => "候选",
            Self::Fuzzy => "模糊音",
            Self::Privacy => "隐私与词库",
            Self::Guide => guide::TITLE,
            Self::About => "关于",
        }
    }

    pub fn rows(self) -> &'static [Row] {
        match self {
            Self::Input => INPUT,
            Self::Candidates => CANDIDATES,
            Self::Fuzzy => FUZZY,
            Self::Privacy => PRIVACY,
            Self::Guide => GUIDE,
            Self::About => ABOUT,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Keyboard,
    Candidates,
    Switch,
    Shield,
    Info,
    Globe,
    Shift,
    Punctuation,
    Shape,
    Font,
    Check,
    Document,
    Folder,
    Brand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    ImportAuxiliary,
    Notices,
    OpenSettings,
    OpenLogs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Widget {
    None,
    Languages,
    Dropdown(Dropdown),
    Toggle(Check),
    Size,
    FuzzyAll,
    Button(Action, &'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    Text(&'static str),
    Auxiliary,
    Version,
    Dictionary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Single,
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    pub icon: Option<Icon>,
    pub title: &'static str,
    pub detail: Detail,
    pub widget: Widget,
    pub edge: Edge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Heading(&'static str),
    Card(Card),
    Preview,
    Chips(&'static str, usize, usize),
    Guide(&'static Group),
}

const GUIDE: &[Row] = &[
    Row::Guide(&guide::START),
    Row::Guide(&guide::LANGUAGES),
    Row::Guide(&guide::PAGING),
    Row::Guide(&guide::PUNCTUATION),
    Row::Guide(&guide::PARTIAL),
    Row::Guide(&guide::JAPANESE),
    Row::Guide(&guide::AUXILIARY),
    Row::Guide(&guide::PRIVACY),
];

const fn card(icon: Icon, title: &'static str, detail: Detail, widget: Widget, edge: Edge) -> Row {
    Row::Card(Card {
        icon: Some(icon),
        title,
        detail,
        widget,
        edge,
    })
}

const fn sub(title: &'static str, detail: Detail, widget: Widget, edge: Edge) -> Row {
    Row::Card(Card {
        icon: None,
        title,
        detail,
        widget,
        edge,
    })
}

use Detail::Text;
use Edge::{Bottom, Middle, Single, Top};
use Widget::{Button, Toggle};

const INPUT: &[Row] = &[
    Row::Heading("拼音"),
    card(
        Icon::Keyboard,
        "拼音方案",
        Text("双拼的键位以小鹤、微软为准；日语罗马字的写法不随方案改变"),
        Widget::Dropdown(Dropdown::Scheme),
        Single,
    ),
    card(
        Icon::Globe,
        "语言",
        Text("中文始终开启；关掉的语言不出候选，也不联想"),
        Widget::Languages,
        Top,
    ),
    sub("日语", Text(""), Toggle(Check::Japanese), Middle),
    sub("英文", Text(""), Toggle(Check::English), Bottom),
    Row::Heading("切换和标点"),
    card(
        Icon::Shift,
        "Shift 切换中英文",
        Text("单按 Shift，在融合输入和英文直输之间切换"),
        Widget::Dropdown(Dropdown::Shift),
        Single,
    ),
    card(
        Icon::Punctuation,
        "标点",
        Text("跟着整句话的语言选标点"),
        Widget::Dropdown(Dropdown::Punctuation),
        Top,
    ),
    sub(
        "连按切换中英文标点",
        Text("连按逗号可在「，」「、」「,」之间切换"),
        Toggle(Check::PunctuationRepeat),
        Bottom,
    ),
    Row::Heading("翻页"),
    card(
        Icon::Keyboard,
        "方向键 ← →",
        Text("PageUp、PageDown 始终可用"),
        Toggle(Check::PagingArrows),
        Top,
    ),
    sub(
        "减号、等号 - =",
        Text("第一页按减号，仍打日语长音"),
        Toggle(Check::PagingMinusEqual),
        Middle,
    ),
    sub(
        "书名号键《 》",
        Text("Shift + 逗号、Shift + 句号"),
        Toggle(Check::PagingBrackets),
        Bottom,
    ),
    Row::Heading("辅助码"),
    card(
        Icon::Shape,
        "辅助码",
        Text("双拼打完末字音节后接着打形码；全拼先按 ["),
        Widget::Dropdown(Dropdown::Auxiliary),
        Top,
    ),
    sub(
        "显示形码",
        Text("候选旁用灰色小字标出形码"),
        Toggle(Check::ShapeCodes),
        Middle,
    ),
    sub(
        "小鹤形码表",
        Detail::Auxiliary,
        Button(Action::ImportAuxiliary, "导入…"),
        Bottom,
    ),
];

const CANDIDATES: &[Row] = &[
    card(
        Icon::Font,
        "候选字号",
        Text("按系统字号的 1、1.5、1.75、2 倍"),
        Widget::Size,
        Top,
    ),
    Row::Preview,
    Row::Heading("输入帮助"),
    card(
        Icon::Check,
        "自动纠错",
        Text("全拼和英文打错时，给出改正后的候选"),
        Toggle(Check::Autocorrect),
        Single,
    ),
];

const FUZZY: &[Row] = &[
    card(
        Icon::Switch,
        "模糊音",
        Text("分不清的音可以互相代替，开得越多，候选越杂"),
        Widget::FuzzyAll,
        Single,
    ),
    Row::Heading("声母"),
    Row::Chips("z、c、s 与 zh、ch、sh，以及 n / l、h / f、r / l", 0, 6),
    Row::Heading("韵母"),
    Row::Chips("前鼻音与后鼻音", 6, 11),
    Row::Heading("f 与 h 开头的整音节"),
    Row::Chips("例如把 fei 和 hui 当成同一个音", 11, FUZZY_GROUPS.len()),
];

const PRIVACY: &[Row] = &[
    card(
        Icon::Shield,
        "无痕模式",
        Text("不学习选词，也不写学习记录"),
        Toggle(Check::Incognito),
        Single,
    ),
    Row::Heading("学习记录"),
    card(
        Icon::Folder,
        "在任务栏菜单里操作",
        Text("导出词库、导入词库或清除学习记录"),
        Widget::None,
        Single,
    ),
];

const ABOUT: &[Row] = &[
    card(
        Icon::Brand,
        "融合输入法",
        Detail::Version,
        Widget::None,
        Single,
    ),
    card(
        Icon::Document,
        "许可证",
        Text("GNU GPL-3.0-only"),
        Button(Action::Notices, "第三方声明"),
        Single,
    ),
    card(
        Icon::Folder,
        "词典",
        Detail::Dictionary,
        Widget::None,
        Single,
    ),
    Row::Heading("高级"),
    sub(
        "设置文件",
        Text("settings.json，和任务栏菜单共用"),
        Button(Action::OpenSettings, "打开"),
        Single,
    ),
    sub(
        "日志目录",
        Text("只记录操作名和错误码，不记打的字"),
        Button(Action::OpenLogs, "打开"),
        Single,
    ),
];

impl Page {
    pub fn icon(self) -> Icon {
        match self {
            Self::Input => Icon::Keyboard,
            Self::Candidates => Icon::Candidates,
            Self::Fuzzy => Icon::Switch,
            Self::Privacy => Icon::Shield,
            Self::Guide => Icon::Document,
            Self::About => Icon::Info,
        }
    }
}

pub fn fuzzy_count(config: &Config) -> usize {
    FUZZY_GROUPS
        .iter()
        .filter(|group| config.fuzzy_enabled(group))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{Action as MenuAction, Item, Menu};
    use crate::settings::tests::Scratch;

    fn command(menu: &Menu, items: &[Item], edit: Edit) -> Option<Edit> {
        items.iter().find_map(|item| match item {
            Item::Submenu(_, entries) => command(menu, entries, edit),
            Item::Command { id, .. } if menu.action(*id) == Some(MenuAction::Edit(edit)) => {
                Some(edit)
            }
            _ => None,
        })
    }

    #[test]
    fn window_controls_and_settings_edits_write_identical_json() {
        let form = Scratch::new();
        let menu = Scratch::new();
        let fixture =
            r#"{"future":{"nested":[1,true]},"english_mode":true,"punctuation_repeat_ms":425}"#;
        for scratch in [&form, &menu] {
            scratch.external_save(fixture, 1);
        }
        let (mut form_store, mut menu_store) = (form.store(), menu.store());
        let mut compare = |choose: &dyn Fn(&Config) -> Option<Edit>| {
            menu_store.refresh().unwrap();
            let config = menu_store.current().0;
            let edit = choose(config).unwrap();
            let model = Menu::new(config, None, false);
            let menu_edit = command(&model, &model.items, edit);
            let in_quick_menu = matches!(
                edit,
                Edit::Scheme("quanpin" | "xiaohe" | "weiruan")
                    | Edit::ToggleJapanese
                    | Edit::ToggleEnglish
                    | Edit::ToggleAutocorrect
                    | Edit::ToggleIncognito
            );
            assert_eq!(menu_edit, in_quick_menu.then_some(edit));
            menu_store.save(menu_edit.unwrap_or(edit)).unwrap();
            form_store.update(choose).unwrap();
            let form_bytes = std::fs::read(form_store.ensure_file().unwrap()).unwrap();
            assert_eq!(
                form_bytes,
                std::fs::read(menu_store.ensure_file().unwrap()).unwrap()
            );
            let json: serde_json::Value = serde_json::from_slice(&form_bytes).unwrap();
            assert_eq!(json["future"], serde_json::json!({"nested":[1,true]}));
            assert_eq!(json["english_mode"], true);
            assert_eq!(json["punctuation_repeat_ms"], 425);
            form_store.current().0.clone()
        };
        for dropdown in [
            Dropdown::Scheme,
            Dropdown::CandidateSize,
            Dropdown::Punctuation,
            Dropdown::Shift,
            Dropdown::Auxiliary,
        ] {
            let count = dropdown.choices().count();
            for index in 0..count {
                let config = compare(&|_| dropdown.choice(index).map(|(_, edit)| edit));
                assert_eq!(dropdown.selection(&config), index);
            }
            assert!(dropdown.choice(count).is_none());
        }
        for control in [
            Check::Japanese,
            Check::English,
            Check::Autocorrect,
            Check::Incognito,
            Check::ShapeCodes,
            Check::PunctuationRepeat,
            Check::PagingArrows,
            Check::PagingMinusEqual,
            Check::PagingBrackets,
        ]
        .into_iter()
        .chain((0..FUZZY_GROUPS.len()).map(Check::Fuzzy))
        {
            let config = compare(&|config| control.edit(!control.checked(config), config));
            let config = compare(&|_| control.edit(!control.checked(&config), &config));
            assert!(control.edit(control.checked(&config), &config).is_none());
        }
        for enabled in [true, false] {
            let config = compare(&|_| Some(Edit::SetAllFuzzy(enabled)));
            assert!((0..FUZZY_GROUPS.len()).all(|i| Check::Fuzzy(i).checked(&config) == enabled));
        }
        let config = compare(&|_| Some(Edit::Aux(None)));
        assert!(!Check::ShapeCodes.enabled(&config));
        assert_eq!(Check::ShapeCodes.edit(true, &config), None);
        assert_eq!(fuzzy_count(&config), 0);
    }

    #[test]
    fn desired_check_value_handles_concurrent_menu_change() {
        let scratch = Scratch::new();
        let mut window = scratch.store();
        let mut menu = scratch.store();
        window.refresh().unwrap();
        assert!(Check::Japanese.checked(window.current().0));
        menu.save(Edit::ToggleJapanese).unwrap();
        menu.save(Edit::ToggleEnglish).unwrap();
        let before = std::fs::read(menu.ensure_file().unwrap()).unwrap();
        window
            .update(|config| Check::Japanese.edit(false, config))
            .unwrap();
        assert_eq!(
            std::fs::read(window.ensure_file().unwrap()).unwrap(),
            before
        );
        assert!(!Check::Japanese.checked(window.current().0));
        assert!(!Check::English.checked(window.current().0));
    }

    #[test]
    fn all_settings_and_actions_are_on_their_pages() {
        assert_eq!(
            Dropdown::Punctuation
                .choices()
                .map(|(label, _)| label)
                .collect::<Vec<_>>(),
            ["跟着语言", "总是全角"]
        );
        let expected = [
            vec![
                Widget::Dropdown(Dropdown::Scheme),
                Widget::Languages,
                Toggle(Check::Japanese),
                Toggle(Check::English),
                Widget::Dropdown(Dropdown::Shift),
                Widget::Dropdown(Dropdown::Punctuation),
                Toggle(Check::PunctuationRepeat),
                Toggle(Check::PagingArrows),
                Toggle(Check::PagingMinusEqual),
                Toggle(Check::PagingBrackets),
                Widget::Dropdown(Dropdown::Auxiliary),
                Toggle(Check::ShapeCodes),
                Button(Action::ImportAuxiliary, "导入…"),
            ],
            vec![Widget::Size, Toggle(Check::Autocorrect)],
            vec![Widget::FuzzyAll],
            vec![Toggle(Check::Incognito)],
            vec![],
            vec![
                Button(Action::Notices, "第三方声明"),
                Button(Action::OpenSettings, "打开"),
                Button(Action::OpenLogs, "打开"),
            ],
        ];
        for (page, expected) in Page::ALL.into_iter().zip(expected) {
            assert!(!page.title().is_empty());
            assert!(matches!(
                page.icon(),
                Icon::Keyboard
                    | Icon::Candidates
                    | Icon::Switch
                    | Icon::Shield
                    | Icon::Document
                    | Icon::Info
            ));
            let mut group = false;
            let mut actual = Vec::new();
            for row in page.rows() {
                match row {
                    Row::Card(Card {
                        icon,
                        title,
                        detail,
                        widget,
                        edge,
                    }) => {
                        assert!(!title.is_empty());
                        assert!(icon.is_some() || matches!(edge, Single | Middle | Bottom));
                        assert!(matches!(
                            detail,
                            Text(_) | Detail::Auxiliary | Detail::Version | Detail::Dictionary
                        ));
                        assert_eq!(group, matches!(edge, Middle | Bottom));
                        group = matches!(edge, Top | Middle);
                        if *widget != Widget::None {
                            actual.push(*widget);
                        }
                    }
                    Row::Preview => {
                        assert_eq!(page, Page::Candidates);
                        assert!(group);
                        group = false;
                    }
                    _ => assert!(!group),
                }
            }
            assert!(!group);
            assert_eq!(actual, expected);
        }
        let chips: Vec<_> = Page::Fuzzy
            .rows()
            .iter()
            .filter_map(|row| match row {
                Row::Chips(_, start, end) => Some(*start..*end),
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(chips, (0..19).collect::<Vec<_>>());
    }
}
