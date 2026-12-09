use crate::settings::{Config, FUZZY_GROUPS};
use crate::settings_form::{Action, Card, Check, Dropdown, Edge, Icon, Page, Row, Widget};

use super::paint::Graphics;

pub(super) mod guide;
use guide::{GuideCard, GuideText};

pub const WIDTH: i32 = 920;
pub const HEIGHT: i32 = 640;
pub const MIN_WIDTH: i32 = 720;
pub const MIN_HEIGHT: i32 = 500;
pub const NAV_WIDTH: f32 = 240.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    pub fn center_y(self) -> f32 {
        self.y + self.h / 2.0
    }

    pub fn inset(self, amount: f32) -> Self {
        Self::new(
            self.x + amount,
            self.y + amount,
            self.w - 2.0 * amount,
            self.h - 2.0 * amount,
        )
    }

    pub fn translate(self, dy: f32) -> Self {
        Self {
            y: self.y + dy,
            ..self
        }
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        (self.x..self.right()).contains(&x) && (self.y..self.bottom()).contains(&y)
    }
}

pub fn dips(px: i32, dpi: u32) -> f32 {
    px as f32 * 96.0 / dpi as f32
}

pub fn pixels(dip: i32, dpi: u32) -> i32 {
    ((i64::from(dip) * i64::from(dpi) + 48) / 96) as i32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Nav(Page),
    Select(Dropdown),
    Toggle(Check),
    Size(usize),
    Fuzzy(usize),
    All(bool),
    Button(Action),
}

#[derive(Clone, Copy, Debug)]
pub struct Control {
    pub target: Target,
    pub bounds: Rect,
}

#[derive(Debug)]
pub(super) enum Item {
    Heading(&'static str, Rect),
    Card(Card, Rect, Rect),
    Preview(Rect),
    ChipPanel(&'static str, Rect),
    Guide(GuideCard),
}

pub struct Layout {
    pub viewport: Rect,
    pub title: Rect,
    pub(super) guide_intro: Option<GuideText>,
    pub(super) items: Vec<Item>,
    pub controls: Vec<Control>,
    pub total: f32,
}

impl Layout {
    pub fn new(page: Page, width: f32, height: f32, graphics: &Graphics, config: &Config) -> Self {
        let viewport = Rect::new(NAV_WIDTH, 0.0, (width - NAV_WIDTH).max(0.0), height);
        let x = NAV_WIDTH + 24.0;
        let w = (viewport.w - 64.0).max(0.0);
        let mut layout = Self {
            viewport,
            title: Rect::new(x, 20.0, w, 36.0),
            guide_intro: None,
            items: Vec::new(),
            controls: Page::ALL
                .into_iter()
                .enumerate()
                .map(|(i, page)| Control {
                    target: Target::Nav(page),
                    bounds: Rect::new(8.0, 68.0 + i as f32 * 40.0, NAV_WIDTH - 16.0, 36.0),
                })
                .collect(),
            total: 0.0,
        };
        let mut content_top = layout.title.bottom() + 20.0;
        let guide = (page == Page::Guide)
            .then(|| guide::GuideLayout::new(w, graphics, config))
            .and_then(Result::ok);
        if let Some(intro) = guide
            .as_ref()
            .and_then(|guide| guide.intro(layout.title).ok())
        {
            content_top = intro.bounds.bottom() + 16.0;
            layout.guide_intro = Some(intro);
        }
        let mut y = content_top;
        for row in page.rows() {
            match *row {
                Row::Heading(text) => {
                    // The first group starts directly after the page title.
                    if y > content_top {
                        y += 18.0;
                    }
                    layout
                        .items
                        .push(Item::Heading(text, Rect::new(x, y, w, 20.0)));
                    y += 28.0;
                }
                Row::Card(card, ..) => {
                    if matches!(card.edge, Edge::Middle | Edge::Bottom) {
                        y -= 4.0;
                    }
                    let side_width = match card.widget {
                        Widget::Dropdown(_) => 200.0,
                        Widget::Toggle(_) => 68.0,
                        Widget::Size => 220.0,
                        Widget::FuzzyAll => 222.0,
                        Widget::Languages => 130.0,
                        Widget::Button(_, title) => {
                            (32 + 14 * title.chars().count()).max(66) as f32
                        }
                        Widget::None => 0.0,
                    };
                    let h = match (card.icon, card.edge, card.widget) {
                        (Some(Icon::Brand), _, _) => 84.0,
                        (_, Edge::Middle | Edge::Bottom, _) => 52.0,
                        (_, _, Widget::Dropdown(_) | Widget::Size | Widget::FuzzyAll)
                            if w < 520.0 =>
                        {
                            84.0
                        }
                        _ => 66.0,
                    };
                    let bounds = Rect::new(x, y, w, h);
                    let side = Rect::new(
                        bounds.right() - 16.0 - side_width,
                        y + (h - 32.0) / 2.0,
                        side_width,
                        32.0,
                    );
                    layout.items.push(Item::Card(card, bounds, side));
                    let mut add = |target, bounds| layout.controls.push(Control { target, bounds });
                    match card.widget {
                        Widget::Dropdown(dropdown) => add(Target::Select(dropdown), side),
                        Widget::Toggle(check) => add(Target::Toggle(check), side),
                        Widget::Size => {
                            for i in 0..4 {
                                add(
                                    Target::Size(i),
                                    Rect::new(
                                        side.x + 3.0 + i as f32 * 54.0,
                                        side.y + 2.0,
                                        52.0,
                                        28.0,
                                    ),
                                );
                            }
                        }
                        Widget::FuzzyAll => {
                            for (i, enabled) in [true, false].into_iter().enumerate() {
                                add(
                                    Target::All(enabled),
                                    Rect::new(side.x + 78.0 + i as f32 * 78.0, side.y, 66.0, 32.0),
                                );
                            }
                        }
                        Widget::Button(action, _) => add(Target::Button(action), side),
                        _ => {}
                    }
                    y += h + 4.0;
                }
                Row::Preview => {
                    y -= 4.0;
                    layout.items.push(Item::Preview(Rect::new(x, y, w, 104.0)));
                    y += 108.0;
                }
                Row::Chips(note, start, end) => {
                    let mut left = x + 52.0;
                    let mut top = y + 58.0;
                    for (i, label) in FUZZY_GROUPS.iter().enumerate().take(end).skip(start) {
                        let chip_width = 46.0 + 7.8 * label.len() as f32;
                        if left + chip_width > x + w - 16.0 && left > x + 52.0 {
                            left = x + 52.0;
                            top += 40.0;
                        }
                        layout.controls.push(Control {
                            target: Target::Fuzzy(i),
                            bounds: Rect::new(left, top, chip_width, 32.0),
                        });
                        left += chip_width + 8.0;
                    }
                    let bottom = top + 48.0;
                    layout
                        .items
                        .push(Item::ChipPanel(note, Rect::new(x, y, w, bottom - y)));
                    y = bottom + 4.0;
                }
                Row::Guide(group) => {
                    if let Some(guide) = &guide
                        && let Ok(card) = guide.card(group, Rect::new(x, y, w, 0.0))
                    {
                        y = card.bounds.bottom() + 10.0;
                        layout.items.push(Item::Guide(card));
                    }
                }
            }
        }
        layout.total = y + 28.0;
        layout
    }

    pub fn max_scroll(&self) -> f32 {
        (self.total - self.viewport.h).max(0.0)
    }

    pub fn bounds(&self, target: Target, scroll: f32) -> Option<Rect> {
        self.controls
            .iter()
            .find(|control| control.target == target)
            .map(|control| self.visible_position(*control, scroll))
    }

    pub fn visible_position(&self, control: Control, scroll: f32) -> Rect {
        if matches!(control.target, Target::Nav(_)) {
            control.bounds
        } else {
            control.bounds.translate(-scroll)
        }
    }

    pub fn hit(&self, x: f32, y: f32, scroll: f32) -> Option<Target> {
        self.controls
            .iter()
            .find(|control| {
                let in_region = match control.target {
                    Target::Nav(_) => {
                        (0.0..NAV_WIDTH).contains(&x) && (0.0..self.viewport.h).contains(&y)
                    }
                    _ => self.viewport.contains(x, y),
                };
                in_region && self.visible_position(**control, scroll).contains(x, y)
            })
            .map(|control| control.target)
    }

    pub fn reveal(&self, target: Target, scroll: f32) -> f32 {
        if matches!(target, Target::Nav(_)) {
            return scroll;
        }
        let Some(bounds) = self.bounds(target, 0.0) else {
            return scroll;
        };
        scroll
            .clamp(
                bounds.bottom() + 12.0 - self.viewport.h,
                (bounds.y - 12.0).max(bounds.bottom() + 12.0 - self.viewport.h),
            )
            .clamp(0.0, self.max_scroll())
    }

    pub fn scrollbar(&self, scroll: f32) -> Option<(Rect, Rect)> {
        if self.max_scroll() == 0.0 {
            return None;
        }
        let track = Rect::new(
            self.viewport.right() - 15.0,
            4.0,
            12.0,
            self.viewport.h - 8.0,
        );
        let height = (track.h * self.viewport.h / self.total)
            .max(24.0)
            .min(track.h);
        let thumb = Rect::new(
            track.x + 4.0,
            track.y + (track.h - height) * scroll / self.max_scroll(),
            4.0,
            height,
        );
        Some((track, thumb))
    }
}

pub struct Flyout {
    pub bounds: Rect,
    pub start: usize,
    pub end: usize,
    pub separator: Option<Rect>,
}

impl Flyout {
    pub fn new(anchor: Rect, viewport: Rect, count: usize, cursor: usize, separate: bool) -> Self {
        let capacity = (((viewport.h - 28.0) / 32.0).floor() as usize).clamp(1, count.min(8));
        let start = (cursor + 1).saturating_sub(capacity);
        let end = start + capacity;
        let has_separator = separate && start < 3 && end > 3;
        let h = 8.0 + 32.0 * capacity as f32 + if has_separator { 9.0 } else { 0.0 };
        let bounds = Rect::new(
            anchor.x,
            (anchor.y - 4.0).clamp(6.0, (viewport.h - h - 6.0).max(6.0)),
            anchor.w,
            h,
        );
        let separator = has_separator.then(|| {
            Rect::new(
                bounds.x + 4.0,
                bounds.y + 8.0 + (3 - start) as f32 * 32.0,
                bounds.w - 8.0,
                1.0,
            )
        });
        Self {
            bounds,
            start,
            end,
            separator,
        }
    }

    pub fn row(&self, index: usize) -> Rect {
        let y = self.bounds.y + 4.0 + (index - self.start) as f32 * 32.0;
        Rect::new(
            self.bounds.x + 4.0,
            y + if index >= 3 && self.separator.is_some() {
                9.0
            } else {
                0.0
            },
            self.bounds.w - 8.0,
            32.0,
        )
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        (self.start..self.end).find(|&i| self.row(i).contains(x, y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn works_at_minimum_default_and_scaled_sizes() {
        let graphics = Graphics::new().unwrap();
        let config = Config::default();
        for page in Page::ALL {
            for (w, h) in [(704, 456), (904, 600), (1360, 800)] {
                let layout = Layout::new(page, w as f32, h as f32, &graphics, &config);
                let scaled = Layout::new(
                    page,
                    dips(pixels(w, 144), 144),
                    dips(pixels(h, 144), 144),
                    &graphics,
                    &config,
                );
                assert_eq!(layout.total, scaled.total);
                assert_eq!(layout.title.y, 20.0);
                assert_eq!(layout.title.h, 36.0);
                assert_eq!(layout.title.y, scaled.title.y);
                let first = match layout.items[0] {
                    Item::Heading(_, rect) | Item::Card(_, rect, _) => rect,
                    Item::Guide(ref card) => card.bounds,
                    _ => panic!("the first row should be a heading or a card"),
                };
                if let Some(intro) = &layout.guide_intro {
                    assert_eq!(first.y - intro.bounds.bottom(), 16.0);
                } else {
                    assert_eq!(first.y - layout.title.bottom(), 20.0);
                }
                for (i, control) in layout.controls.iter().enumerate() {
                    let r = control.bounds;
                    assert_eq!(r.w, scaled.controls[i].bounds.w);
                    assert!(r.x >= 0.0 && r.right() < w as f32);
                    for other in &layout.controls[..i] {
                        let q = other.bounds;
                        assert!(
                            r.right() <= q.x
                                || q.right() <= r.x
                                || r.bottom() <= q.y
                                || q.bottom() <= r.y
                        );
                    }
                    let scroll = layout.reveal(control.target, 0.0);
                    let r = layout.visible_position(*control, scroll);
                    assert!(r.y >= 0.0 && r.bottom() <= h as f32);
                    assert_eq!(
                        layout.hit(r.x + r.w / 2.0, r.center_y(), scroll),
                        Some(control.target)
                    );
                }
            }
        }
    }

    #[test]
    fn guide_uses_settings_fonts_and_fits_in_both_layouts() {
        use windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS;

        let graphics = Graphics::new().unwrap();
        let mut config = Config::default();
        for (width, stacked) in [(704.0, true), (855.0, true), (856.0, false), (904.0, false)] {
            let expected = Layout::new(Page::Guide, width, 452.0, &graphics, &config);
            for (size, _) in crate::settings::CandidateSize::CHOICES {
                config.candidate_size = size;
                let layout = Layout::new(Page::Guide, width, 452.0, &graphics, &config);
                assert_eq!(layout.total, expected.total);
                assert_eq!(layout.items.len(), Page::Guide.rows().len());
                assert!(layout.scrollbar(0.0).is_some());
                let mut last = layout.guide_intro.as_ref().unwrap().bounds.bottom();
                let mut description_x = None;
                for item in &layout.items {
                    let Item::Guide(card) = item else {
                        panic!("expected a guide card")
                    };
                    let bounds = card.bounds;
                    let inner = bounds.inset(16.0);
                    assert!(bounds.y > last);
                    last = bounds.bottom();
                    let scroll = (bounds.bottom() - layout.viewport.h).max(0.0);
                    assert!(scroll <= layout.max_scroll());
                    let inside = |r: Rect| {
                        assert!(
                            r.x >= inner.x && r.right() <= inner.right() + 0.01,
                            "{r:?} in {bounds:?}"
                        );
                        assert!(r.y >= bounds.y && r.bottom() <= bounds.bottom());
                    };
                    let mut row_bottom = card.title.bounds.bottom();
                    for row in &card.rows {
                        let body = row.description.bounds;
                        assert_eq!(*description_x.get_or_insert(body.x), body.x);
                        let mut metrics = DWRITE_TEXT_METRICS::default();
                        unsafe { row.description.layout.GetMetrics(&mut metrics) }.unwrap();
                        assert!(metrics.width <= metrics.layoutWidth);
                        assert!(metrics.height <= metrics.layoutHeight);
                        let mut size = 0.0;
                        unsafe { row.description.layout.GetFontSize(0, &mut size, None) }.unwrap();
                        assert_eq!(size, super::super::paint::TEXT_SIZE);
                        assert!(body.y >= row_bottom);
                        inside(body);
                        if stacked {
                            assert_eq!(body.x, inner.x);
                        } else {
                            let left_width = body.x - inner.x - 20.0;
                            assert!(
                                (inner.w * 0.30 - 0.01..=inner.w * 0.42 + 0.01)
                                    .contains(&left_width)
                            );
                        }
                        if let Some(note) = &row.note {
                            assert_eq!(note.bounds.x, body.x);
                            assert!(note.bounds.y > body.bottom());
                            inside(note.bounds);
                        }
                        let mut bottom = row
                            .note
                            .as_ref()
                            .unwrap_or(&row.description)
                            .bounds
                            .bottom();
                        for span in &row.trigger {
                            let r = span.keycap.unwrap_or(span.text.bounds);
                            inside(r);
                            assert!(r.y >= row_bottom);
                            if stacked {
                                assert!(r.bottom() < body.y);
                            } else {
                                assert!(r.right() < body.x);
                            }
                            bottom = bottom.max(r.bottom());
                        }
                        row_bottom = bottom;
                    }
                    for note in &card.footnotes {
                        assert!(note.bounds.y > row_bottom);
                        inside(note.bounds);
                        row_bottom = note.bounds.bottom();
                    }
                    if let Some(block) = &card.examples {
                        inside(block.bounds);
                        assert!(block.bounds.y > row_bottom);
                        for span in &block.spans {
                            let r = span.keycap.unwrap_or(span.text.bounds);
                            assert!(r.x > block.bounds.x && r.right() < block.bounds.right());
                            assert!(r.y > block.bounds.y && r.bottom() < block.bounds.bottom());
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn guide_examples_wrap_as_whole_examples() {
        let graphics = Graphics::new().unwrap();
        let config = Config::default();
        for (width, same_line) in [(704.0, true), (520.0, false)] {
            let layout = Layout::new(Page::Guide, width, 452.0, &graphics, &config);
            let Item::Guide(card) = &layout.items[0] else {
                panic!("expected a guide card")
            };
            let examples = card.examples.as_ref().unwrap();
            let first = examples.spans[0].keycap.unwrap();
            let second = examples.spans[3].keycap.unwrap();
            assert_eq!(first.y == second.y, same_line);
            let (groups, rest) = examples.spans.as_chunks::<3>();
            assert!(rest.is_empty());
            for spans in groups {
                let key = spans[0].keycap.unwrap();
                for span in &spans[1..] {
                    assert_eq!(span.text.bounds.center_y(), key.center_y());
                    assert!(span.text.bounds.right() < examples.bounds.right());
                }
            }
        }
    }

    #[test]
    fn flyout_reveals_last_choice_at_minimum_size() {
        let graphics = Graphics::new().unwrap();
        let layout = Layout::new(Page::Input, 704.0, 456.0, &graphics, &Config::default());
        let anchor = Rect::new(488.0, 420.0, 200.0, 32.0);
        for cursor in [0, 17] {
            let popup = Flyout::new(anchor, layout.viewport, 18, cursor, true);
            let row = popup.row(cursor);
            assert!(popup.bounds.bottom() <= layout.viewport.bottom());
            assert_eq!(popup.hit(row.x + 2.0, row.center_y()), Some(cursor));
        }
    }
}
