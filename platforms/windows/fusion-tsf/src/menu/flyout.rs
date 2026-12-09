use super::{Action, DICTIONARY, Entry, Item, LANGUAGES, MODES, Menu, MenuItem, SCHEMES_LABEL};
use crate::settings::Edit;

pub(crate) const ROOT_WIDTH: f32 = 300.0;
pub(crate) const SUB_WIDTH: f32 = 220.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub(crate) const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub(crate) fn right(self) -> f32 {
        self.x + self.w
    }

    pub(crate) fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub(crate) fn contains(self, x: f32, y: f32) -> bool {
        (self.x..self.right()).contains(&x) && (self.y..self.bottom()).contains(&y)
    }

    pub(crate) fn root_at(self, click: (f32, f32), work: Self) -> Option<Self> {
        let (x, y) = click;
        let (x, y) = if x < work.x {
            (work.x + 8.0, y - self.h)
        } else if x >= work.right() {
            (work.right() - self.w - 8.0, y - self.h)
        } else {
            let y =
                if y < work.y || (y - self.h - 8.0 < work.y && y + 8.0 + self.h <= work.bottom()) {
                    work.y.max(y) + 8.0
                } else {
                    work.bottom().min(y) - self.h - 8.0
                };
            (x - self.w, y)
        };
        self.fit(x, y, work).map(|mut rect| {
            let side_space = SUB_WIDTH + 4.0;
            if rect.x - side_space < work.x
                && rect.right() + side_space > work.right()
                && rect.w + side_space <= work.w
            {
                // Reserve room for a child even when a narrow display has a centered icon.
                let room_left = work.x + side_space;
                let room_right = work.right() - rect.w - side_space;
                rect.x = if room_left - rect.x <= rect.x - room_right {
                    room_left
                } else {
                    room_right
                };
            }
            rect
        })
    }

    pub(crate) fn child_at(
        self,
        root: Self,
        anchor: Self,
        group: Group,
        work: Self,
    ) -> Option<Self> {
        let left = root.x - 4.0 - self.w;
        let right = root.right() + 4.0;
        let x = if left >= work.x {
            left
        } else if right + self.w <= work.right() {
            right
        } else {
            // An overlap would cover the parent control.
            return None;
        };
        let y = match group {
            Group::Scheme => root.y + anchor.y - 4.0,
            Group::Dictionary => root.y + anchor.bottom() + 4.0 - self.h,
        };
        self.fit(x, y, work)
    }

    fn fit(self, x: f32, y: f32, work: Self) -> Option<Self> {
        (self.w <= work.w && self.h <= work.h).then(|| {
            Self::new(
                x.clamp(work.x, work.right() - self.w),
                y.clamp(work.y, work.bottom() - self.h),
                self.w,
                self.h,
            )
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Group {
    Scheme,
    Dictionary,
}

impl Group {
    fn from_label(label: &str) -> Option<Self> {
        match label {
            SCHEMES_LABEL => Some(Self::Scheme),
            DICTIONARY => Some(Self::Dictionary),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Target {
    Group(Group),
    Command(Action),
    Chinese,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Style {
    Mode,
    Language,
    Retry,
    Row,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Hit {
    pub pane: Option<Group>,
    pub target: Target,
    pub disabled: bool,
}

pub(crate) enum Content<'a> {
    Header {
        subtitle: String,
    },
    SegmentTrack,
    LanguageLabel,
    Separator,
    Status(&'a str),
    Group(Group, &'a str, &'a str),
    Command {
        target: Target,
        entry: Entry<'a>,
        style: Style,
    },
}

pub(crate) struct Element<'a> {
    pub rect: Rect,
    pub content: Content<'a>,
}

impl Element<'_> {
    pub(crate) fn hit(&self, pane: Option<Group>) -> Option<Hit> {
        let (target, disabled) = match &self.content {
            Content::Group(group, _, _) => (Target::Group(*group), false),
            Content::Command { target, entry, .. } => (*target, entry.disabled),
            _ => return None,
        };
        Some(Hit {
            pane,
            target,
            disabled,
        })
    }
}

pub(crate) struct Panel<'a> {
    pub bounds: Rect,
    pub elements: Vec<Element<'a>>,
    pane: Option<Group>,
}

impl<'a> Panel<'a> {
    pub(crate) fn new(menu: &'a Menu, pane: Option<Group>) -> Self {
        let mut panel = Self {
            bounds: Rect::new(
                0.0,
                0.0,
                if pane.is_some() {
                    SUB_WIDTH
                } else {
                    ROOT_WIDTH
                },
                0.0,
            ),
            elements: Vec::new(),
            pane,
        };
        let mut y = 4.0;
        if pane.is_none() {
            let mut subtitle = format!("{} · 中文", menu.scheme);
            if let Some(Item::Submenu(_, languages)) = menu
                .items
                .iter()
                .find(|item| matches!(item, Item::Submenu(LANGUAGES, _)))
            {
                for item in languages {
                    if let MenuItem::Entry(entry) = item.presentation()
                        && entry.checked
                        && !entry.disabled
                    {
                        subtitle.push_str(" · ");
                        subtitle.push_str(entry.text);
                    }
                }
            }
            panel.push(
                Rect::new(4.0, y, ROOT_WIDTH - 8.0, 54.0),
                Content::Header { subtitle },
            );
            y += 54.0;
        }
        let items = pane.map_or(menu.items.as_slice(), |group| {
            menu.items
                .iter()
                .find_map(|item| match item {
                    Item::Submenu(label, items) if Group::from_label(label) == Some(group) => {
                        Some(items.as_slice())
                    }
                    _ => None,
                })
                .unwrap_or_default()
        });
        for item in items {
            match item {
                Item::Submenu(MODES, children) => {
                    panel.push(Rect::new(12.0, y + 2.0, 276.0, 34.0), Content::SegmentTrack);
                    for (i, child) in children.iter().enumerate() {
                        panel.command(
                            menu,
                            child,
                            Rect::new(15.0 + 136.0 * i as f32, y + 5.0, 134.0, 28.0),
                            Style::Mode,
                        );
                    }
                    y += 44.0;
                }
                Item::Submenu(LANGUAGES, children) => {
                    panel.push(Rect::new(16.0, y + 2.0, 36.0, 28.0), Content::LanguageLabel);
                    for (i, child) in children.iter().enumerate() {
                        panel.command(
                            menu,
                            child,
                            Rect::new(56.0 + 72.0 * i as f32, y + 2.0, 66.0, 28.0),
                            Style::Language,
                        );
                    }
                    y += 38.0;
                }
                Item::Submenu(label, _) => {
                    let group = Group::from_label(label).expect("common menu group");
                    let detail = if group == Group::Scheme {
                        menu.scheme
                    } else {
                        ""
                    };
                    panel.push(
                        Rect::new(4.0, y, ROOT_WIDTH - 8.0, 36.0),
                        Content::Group(group, label, detail),
                    );
                    y += 36.0;
                }
                Item::Separator => {
                    panel.push(
                        Rect::new(4.0, y + 4.0, panel.bounds.w - 8.0, 1.0),
                        Content::Separator,
                    );
                    y += 9.0;
                }
                Item::Status(text) => {
                    panel.push(Rect::new(12.0, y, 220.0, 40.0), Content::Status(text));
                    y += 42.0;
                }
                Item::Command { id, .. } if menu.action(*id) == Some(Action::RetryMemory) => {
                    panel.command(
                        menu,
                        item,
                        Rect::new(236.0, y - 36.0, 52.0, 28.0),
                        Style::Retry,
                    );
                }
                Item::Command { .. } => {
                    panel.command(
                        menu,
                        item,
                        Rect::new(4.0, y, panel.bounds.w - 8.0, 36.0),
                        Style::Row,
                    );
                    y += 36.0;
                }
            }
        }
        panel.bounds.h = y + 4.0;
        panel
    }

    fn push(&mut self, rect: Rect, content: Content<'a>) {
        self.elements.push(Element { rect, content });
    }

    fn command(&mut self, menu: &Menu, item: &'a Item, rect: Rect, style: Style) {
        if let MenuItem::Entry(entry) = item.presentation() {
            let target = menu
                .action(entry.id)
                .map_or(Target::Chinese, Target::Command);
            self.push(
                rect,
                Content::Command {
                    target,
                    entry,
                    style,
                },
            );
        }
    }

    pub(crate) fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.elements
            .iter()
            .filter(|element| element.rect.contains(x, y))
            .find_map(|element| element.hit(self.pane))
    }

    pub(crate) fn anchor(&self, group: Group) -> Option<Rect> {
        self.elements
            .iter()
            .find_map(|element| match element.content {
                Content::Group(id, _, _) if id == group => Some(element.rect),
                _ => None,
            })
    }

    fn selectable(&self) -> impl DoubleEndedIterator<Item = Hit> + '_ {
        self.elements
            .iter()
            .filter_map(|element| element.hit(self.pane))
            .filter(|hit| !hit.disabled)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Key {
    Next,
    Previous,
    Left,
    Right,
    Accept,
    Escape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    Close,
    Dispatch { action: Action, keep_open: bool },
}

#[derive(Default)]
pub(crate) struct Navigation {
    pub open: Option<Group>,
    pub focus: Option<Hit>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
}

impl Navigation {
    pub(crate) fn refresh(&mut self, menu: &Menu) {
        let root = Panel::new(menu, None);
        let child = self.open.map(|group| Panel::new(menu, Some(group)));
        let contains = |hit: &Hit| {
            let panel = if hit.pane.is_some() {
                child.as_ref()
            } else {
                Some(&root)
            };
            panel.is_some_and(|panel| {
                panel
                    .elements
                    .iter()
                    .any(|element| element.hit(panel.pane).as_ref() == Some(hit))
            })
        };
        self.focus = self.focus.filter(contains);
        self.hover = self.hover.filter(contains);
        self.pressed = self.pressed.filter(contains);
    }

    pub(crate) fn mouse_move(&mut self, hit: Option<Hit>, in_root: bool) {
        self.hover = hit;
        if in_root {
            self.open = match hit.map(|hit| hit.target) {
                Some(Target::Group(group)) => Some(group),
                _ => None,
            };
        }
    }

    pub(crate) fn mouse_down(&mut self, hit: Option<Hit>) {
        self.focus = None;
        self.pressed = hit.filter(|hit| !hit.disabled);
    }

    pub(crate) fn mouse_up(&mut self, hit: Option<Hit>) -> Effect {
        let pressed = self.pressed.take();
        hit.filter(|hit| Some(*hit) == pressed)
            .map_or(Effect::None, |hit| self.activate(hit))
    }

    pub(crate) fn key(&mut self, key: Key, menu: &Menu) -> Effect {
        let root = Panel::new(menu, None);
        let open = self.open;
        let sub = open.map(|group| Panel::new(menu, Some(group)));
        match key {
            Key::Next | Key::Previous => {
                let panel = sub.as_ref().unwrap_or(&root);
                let steps: Vec<_> = panel.selectable().collect();
                let previous = matches!(key, Key::Previous);
                self.focus = match steps.len() {
                    0 => self.focus,
                    len => {
                        let index = steps.iter().position(|hit| Some(*hit) == self.focus);
                        let index = match (index, previous) {
                            (Some(i), true) => (i + len - 1) % len,
                            (Some(i), false) => (i + 1) % len,
                            (None, true) => len - 1,
                            (None, false) => 0,
                        };
                        Some(steps[index])
                    }
                };
                self.hover = None;
            }
            Key::Left | Key::Escape if open.is_some() => {
                self.open = None;
                self.hover = None;
                self.focus = root
                    .selectable()
                    .find(|hit| matches!(hit.target, Target::Group(group) if Some(group) == open));
            }
            Key::Escape => return Effect::Close,
            Key::Right | Key::Accept => {
                if let Some(hit) = self.focus.or(self.hover) {
                    if let Target::Group(group) = hit.target {
                        self.open = Some(group);
                        self.hover = None;
                        self.focus = Panel::new(menu, self.open)
                            .selectable()
                            .next()
                            .or(Some(hit));
                    } else if matches!(key, Key::Accept) {
                        return self.activate(hit);
                    }
                }
            }
            Key::Left => {}
        }
        Effect::None
    }

    fn activate(&mut self, hit: Hit) -> Effect {
        if hit.disabled {
            return Effect::None;
        }
        match hit.target {
            Target::Group(group) => {
                self.open = Some(group);
                Effect::None
            }
            Target::Command(action) => Effect::Dispatch {
                action,
                keep_open: matches!(
                    action,
                    Action::InputMode(_)
                        | Action::RetryMemory
                        | Action::Edit(
                            Edit::ToggleAutocorrect
                                | Edit::ToggleIncognito
                                | Edit::ToggleJapanese
                                | Edit::ToggleEnglish
                        )
                ),
            },
            Target::Chinese => Effect::None,
        }
    }
}

#[cfg(test)]
mod tests;
