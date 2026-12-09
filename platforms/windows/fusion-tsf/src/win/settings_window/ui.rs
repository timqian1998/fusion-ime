use std::time::Instant;

use crate::settings::Config;
use crate::settings_form::{Check, Dropdown, Page};

use super::layout::{HEIGHT, Item, Layout, Target, WIDTH};
use super::paint::{Hot, OpenList};

#[derive(Clone, Copy)]
pub(super) struct Slide {
    pub(super) check: Check,
    pub(super) from: f32,
    pub(super) to: f32,
    pub(super) started: Instant,
}

impl Slide {
    pub(super) fn linear(self) -> f32 {
        (self.started.elapsed().as_secs_f32() / 0.15).min(1.0)
    }

    pub(super) fn position(self) -> f32 {
        let progress = 1.0 - (1.0 - self.linear()).powi(3);
        self.from + (self.to - self.from) * progress
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Hit {
    Control(Target),
    Choice(usize),
    Thumb(f32),
    Track,
    Outside,
}

pub(super) struct Ui {
    pub(super) page: Page,
    pub(super) layout: Layout,
    pub(super) dpi: u32,
    pub(super) scroll: f32,
    pub(super) focus: Target,
    pub(super) show_focus: bool,
    pub(super) hot: Hot,
    pub(super) pressed: Option<Hit>,
    pub(super) dragging: Option<f32>,
    pub(super) list: Option<OpenList>,
    pub(super) slide: Option<Slide>,
}

impl Ui {
    pub(super) fn new(graphics: &super::Graphics) -> Self {
        Self {
            page: Page::Input,
            layout: Layout::new(
                Page::Input,
                WIDTH as f32,
                HEIGHT as f32,
                graphics,
                &Config::default(),
            ),
            dpi: 96,
            scroll: 0.0,
            focus: Target::Nav(Page::Input),
            show_focus: false,
            hot: Hot::default(),
            pressed: None,
            dragging: None,
            list: None,
            slide: None,
        }
    }

    pub(super) fn relayout(
        &mut self,
        dpi: u32,
        width: f32,
        height: f32,
        graphics: &super::Graphics,
        config: &Config,
    ) {
        self.dpi = dpi;
        self.layout = Layout::new(self.page, width, height, graphics, config);
        self.scroll_to(self.scroll);
    }

    pub(super) fn scroll_to(&mut self, scroll: f32) {
        self.scroll = scroll.clamp(0.0, self.layout.max_scroll());
    }

    pub(super) fn focus(&mut self, target: Target, keyboard: bool) {
        self.focus = target;
        self.show_focus = keyboard;
        if keyboard {
            self.scroll = self.layout.reveal(target, self.scroll);
        }
    }

    pub(super) fn hit(&self, x: f32, y: f32) -> Hit {
        if let Some(popup) = self
            .list
            .and_then(|list| list.geometry(&self.layout, self.scroll))
        {
            return popup.hit(x, y).map_or(Hit::Outside, Hit::Choice);
        }
        if let Some((track, thumb)) = self.layout.scrollbar(self.scroll) {
            if y >= thumb.y && y < thumb.bottom() && track.contains(x, y) {
                return Hit::Thumb(y - thumb.y);
            }
            if track.contains(x, y) {
                return Hit::Track;
            }
        }
        self.layout
            .hit(x, y, self.scroll)
            .map_or(Hit::Outside, Hit::Control)
    }

    pub(super) fn hover(&mut self, x: f32, y: f32) {
        let hit = self.hit(x, y);
        self.hot.target = if let Hit::Control(target) = hit {
            Some(target)
        } else {
            None
        };
        self.hot.card = self.layout.items.iter().position(
            |item| matches!(item, Item::Card(_, r, _) if r.translate(-self.scroll).contains(x, y)),
        );
        if let Some(list) = &mut self.list {
            list.hovered = if let Hit::Choice(i) = hit {
                Some(i)
            } else {
                None
            };
        }
    }

    pub(super) fn shift_list(&mut self, step: isize) {
        if let Some(list) = &mut self.list {
            list.cursor = list
                .cursor
                .saturating_add_signed(step)
                .min(list.dropdown.choices().count() - 1);
            list.from_keyboard = true;
            list.hovered = None;
        }
    }

    pub(super) fn next_tab(&mut self, config: &Config, reverse: bool) {
        let choice = Dropdown::CandidateSize.selection(config);
        let order: Vec<_> = self
            .layout
            .controls
            .iter()
            .map(|c| c.target)
            .filter(|target| match target {
                Target::Size(i) => *i == choice,
                _ => enabled(*target, config),
            })
            .collect();
        let i = order.iter().position(|&target| target == self.focus);
        let next = match (i, reverse) {
            (Some(i), false) => (i + 1) % order.len(),
            (Some(i), true) => (i + order.len() - 1) % order.len(),
            (None, true) => order.len() - 1,
            (None, false) => 0,
        };
        self.focus(order[next], true);
    }
}

pub(super) fn enabled(target: Target, config: &Config) -> bool {
    !matches!(target, Target::Toggle(check) if !check.enabled(config))
}

pub(super) fn next_page(page: Page, step: isize) -> Page {
    let index = Page::ALL.iter().position(|&p| p == page).unwrap_or(0);
    Page::ALL[(index as isize + step).rem_euclid(Page::ALL.len() as isize) as usize]
}
