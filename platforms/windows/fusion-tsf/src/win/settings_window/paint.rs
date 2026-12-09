use std::cell::RefCell;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::core::{BOOL, PCWSTR, Result, w};

use crate::settings::{Config, FUZZY_GROUPS};
use crate::settings_form::{Check, Detail, Dropdown, Edge, Icon, Page, Widget, fuzzy_count};

use super::icon::BrandBitmaps;
use super::layout::guide::{GuideCard, GuideSpan, GuideText};
use super::layout::{Flyout, Item, Layout, Rect, Target};
use super::theme::{Theme, color, mix};

pub(super) const TEXT_SIZE: f32 = 14.0;
pub(super) const DETAIL_SIZE: f32 = 12.0;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Face {
    Body,
    Medium,
    Strong,
    Mono,
    Icon,
}

pub struct Graphics {
    pub factory: ID2D1Factory,
    write: IDWriteFactory,
    latin: PCWSTR,
    mono: PCWSTR,
    icons: PCWSTR,
    brand_bitmaps: RefCell<BrandBitmaps>,
    formats: RefCell<Vec<(f32, Face, IDWriteTextFormat)>>,
}

impl Graphics {
    pub fn new() -> Result<Self> {
        let factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let write: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let mut collection = None;
        unsafe { write.GetSystemFontCollection(&mut collection, false)? };
        let exists = |name| {
            let mut exists = BOOL(0);
            collection.as_ref().is_some_and(|fonts| {
                unsafe { fonts.FindFamilyName(name, &mut 0, &mut exists) }.is_ok()
                    && exists.as_bool()
            })
        };
        let latin = [w!("Segoe UI Variable Text"), w!("Segoe UI Variable")]
            .into_iter()
            .find(|&name| exists(name))
            .unwrap_or(w!("Segoe UI"));
        let mono = if exists(w!("Cascadia Mono")) {
            w!("Cascadia Mono")
        } else {
            w!("Consolas")
        };
        let icons = if exists(w!("Segoe Fluent Icons")) {
            w!("Segoe Fluent Icons")
        } else {
            w!("Segoe MDL2 Assets")
        };
        Ok(Self {
            factory,
            write,
            latin,
            mono,
            icons,
            brand_bitmaps: RefCell::default(),
            formats: RefCell::default(),
        })
    }

    fn format(&self, size: f32, face: Face) -> Result<IDWriteTextFormat> {
        let mut formats = self.formats.borrow_mut();
        if let Some((_, _, format)) = formats.iter().find(|(s, f, _)| *s == size && *f == face) {
            return Ok(format.clone());
        }
        let family = match face {
            Face::Body | Face::Medium | Face::Strong => self.latin,
            Face::Mono => self.mono,
            Face::Icon => self.icons,
        };
        let weight = match face {
            Face::Strong => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            Face::Medium => DWRITE_FONT_WEIGHT_MEDIUM,
            _ => DWRITE_FONT_WEIGHT_NORMAL,
        };
        let format = unsafe {
            self.write.CreateTextFormat(
                family,
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("zh-CN"),
            )?
        };
        formats.push((size, face, format.clone()));
        Ok(format)
    }

    fn text_layout(
        &self,
        s: &str,
        r: Rect,
        size: f32,
        face: Face,
        alignment: DWRITE_TEXT_ALIGNMENT,
        wrap: bool,
    ) -> Result<IDWriteTextLayout> {
        let units: Vec<_> = s.encode_utf16().collect();
        let format = self.format(size, face)?;
        let layout = unsafe { self.write.CreateTextLayout(&units, &format, r.w, r.h)? };
        unsafe {
            let _ = layout.SetTextAlignment(alignment);
            let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = layout.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_EMERGENCY_BREAK
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            if !wrap
                && face != Face::Icon
                && let Ok(sign) = self.write.CreateEllipsisTrimmingSign(&format)
            {
                let _ = layout.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    },
                    &sign,
                );
            }
            if face != Face::Icon {
                let mut start = None;
                for (i, unit) in units.iter().copied().chain([0]).enumerate() {
                    if matches!(unit, 0x3000..=0x30ff | 0x3400..=0x9fff | 0xff00..=0xffef) {
                        start.get_or_insert(i);
                    } else if let Some(start) = start.take() {
                        let _ = layout.SetFontFamilyName(
                            w!("Microsoft YaHei UI"),
                            DWRITE_TEXT_RANGE {
                                startPosition: start as u32,
                                length: (i - start) as u32,
                            },
                        );
                    }
                }
            }
        }
        Ok(layout)
    }

    pub(super) fn guide_text(
        &self,
        text: &str,
        font_size: f32,
        face: Face,
        width: f32,
    ) -> Result<(IDWriteTextLayout, DWRITE_TEXT_METRICS)> {
        let body = self.text_layout(
            text,
            Rect::new(0.0, 0.0, width, 0.0),
            font_size,
            face,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            true,
        )?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        unsafe {
            body.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            body.GetMetrics(&mut metrics)?;
            body.SetMaxHeight(metrics.height.ceil())?;
        }
        Ok((body, metrics))
    }

    pub fn window_target(
        &self,
        hwnd: HWND,
        width: u32,
        height: u32,
        dpi: u32,
    ) -> Result<ID2D1HwndRenderTarget> {
        unsafe {
            self.factory.CreateHwndRenderTarget(
                &target_properties(dpi),
                &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd,
                    pixelSize: D2D_SIZE_U { width, height },
                    presentOptions: D2D1_PRESENT_OPTIONS_NONE,
                },
            )
        }
    }

    pub fn draw(&self, target: &ID2D1RenderTarget, view: &View<'_>) -> Result<()> {
        let brush = unsafe { target.CreateSolidColorBrush(&view.theme.text, None)? };
        let painter = Painter {
            graphics: self,
            target,
            brush,
            pixel: 96.0 / view.dpi as f32,
        };
        unsafe {
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.BeginDraw();
            let background = if view.mica {
                color(0, 0.0)
            } else {
                view.theme.backdrop
            };
            target.Clear(Some(&background));
        }
        painter.scene(view);
        unsafe { target.EndDraw(None, None) }
    }
}

pub fn target_properties(dpi: u32) -> D2D1_RENDER_TARGET_PROPERTIES {
    D2D1_RENDER_TARGET_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi as f32,
        dpiY: dpi as f32,
        ..Default::default()
    }
}

#[derive(Clone, Copy, Default)]
pub struct Hot {
    pub target: Option<Target>,
    pub pressed: Option<Target>,
    pub card: Option<usize>,
}

#[derive(Clone, Copy)]
pub struct OpenList {
    pub dropdown: Dropdown,
    pub cursor: usize,
    pub hovered: Option<usize>,
    pub from_keyboard: bool,
}

pub struct View<'a> {
    pub dpi: u32,
    pub mica: bool,
    pub theme: &'a Theme,
    pub page: Page,
    pub layout: &'a Layout,
    pub config: &'a Config,
    pub scroll: f32,
    pub hot: Hot,
    pub focus: Option<Target>,
    pub list: Option<OpenList>,
    pub slide: Option<(Check, f32)>,
    pub auxiliary_loaded: bool,
    pub dictionary: &'a str,
}

impl OpenList {
    pub fn geometry(self, layout: &Layout, scroll: f32) -> Option<Flyout> {
        let anchor = layout.bounds(Target::Select(self.dropdown), scroll)?;
        Some(Flyout::new(
            anchor,
            layout.viewport,
            self.dropdown.choices().count(),
            self.cursor,
            self.dropdown == Dropdown::Scheme,
        ))
    }
}

pub(crate) struct Painter<'a> {
    pub(crate) graphics: &'a Graphics,
    pub(crate) target: &'a ID2D1RenderTarget,
    pub(crate) brush: ID2D1SolidColorBrush,
    pub(crate) pixel: f32,
}

fn native(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    }
}

fn rounded(r: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: native(r),
        radiusX: radius,
        radiusY: radius,
    }
}

impl Painter<'_> {
    pub(crate) fn fill(&self, r: Rect, radius: f32, color: D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(&color);
            if radius == 0.0 {
                self.target.FillRectangle(&native(r), &self.brush);
            } else {
                self.target
                    .FillRoundedRectangle(&rounded(r, radius), &self.brush);
            }
        }
    }

    pub(crate) fn stroke(&self, r: Rect, radius: f32, color: D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(&color);
            self.target.DrawRoundedRectangle(
                &rounded(r.inset(self.pixel / 2.0), radius),
                &self.brush,
                self.pixel,
                None,
            );
        }
    }

    pub(crate) fn clip(&self, r: Rect, draw: impl FnOnce()) {
        unsafe {
            self.target
                .PushAxisAlignedClip(&native(r), D2D1_ANTIALIAS_MODE_ALIASED)
        };
        draw();
        unsafe { self.target.PopAxisAlignedClip() };
    }

    pub(crate) fn label(&self, s: &str, r: Rect, size: f32, face: Face, color: D2D1_COLOR_F) {
        self.text(
            s,
            r,
            size,
            face,
            color,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
    }

    pub(crate) fn center(&self, s: &str, r: Rect, size: f32, face: Face, color: D2D1_COLOR_F) {
        self.text(s, r, size, face, color, DWRITE_TEXT_ALIGNMENT_CENTER, false);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn text(
        &self,
        s: &str,
        r: Rect,
        size: f32,
        face: Face,
        color: D2D1_COLOR_F,
        alignment: DWRITE_TEXT_ALIGNMENT,
        wrap: bool,
    ) {
        if s.is_empty() || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let Ok(layout) = self.graphics.text_layout(s, r, size, face, alignment, wrap) else {
            return;
        };
        self.draw_text_layout(&layout, r.x, r.y, color);
    }

    fn draw_text_layout(&self, layout: &IDWriteTextLayout, x: f32, y: f32, color: D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(&color);
            let mut origin = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default().startPoint;
            origin.X = x;
            origin.Y = y;
            self.target
                .DrawTextLayout(origin, layout, &self.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
    }

    fn guide_text(&self, text: &GuideText, scroll: f32, color: D2D1_COLOR_F) {
        self.draw_text_layout(&text.layout, text.bounds.x, text.bounds.y - scroll, color);
    }

    fn guide_span(&self, span: &GuideSpan, scroll: f32, theme: &Theme) {
        if let Some(key) = span.keycap {
            let key = key.translate(-scroll);
            let border = if theme.high_contrast {
                theme.text
            } else {
                self.fill(key, 4.0, theme.hover);
                theme.control_bottom
            };
            self.stroke(key, 4.0, border);
        }
        let color = if span.muted {
            theme.secondary
        } else {
            theme.text
        };
        self.guide_text(&span.text, scroll, color);
    }

    fn guide_card(&self, card: &GuideCard, bounds: Rect, scroll: f32, theme: &Theme) {
        self.panel(bounds, Edge::Single, theme, false);
        self.guide_text(&card.title, scroll, theme.text);
        for row in &card.rows {
            if let Some(y) = row.divider_y {
                let inset = card.title.bounds.x - bounds.x;
                self.fill(
                    Rect::new(
                        bounds.x + inset,
                        y - scroll,
                        bounds.w - 2.0 * inset,
                        self.pixel,
                    ),
                    0.0,
                    theme.divider,
                );
            }
            for span in &row.trigger {
                self.guide_span(span, scroll, theme);
            }
            self.guide_text(&row.description, scroll, theme.text);
            if let Some(note) = &row.note {
                self.guide_text(note, scroll, theme.secondary);
            }
        }
        for footnote in &card.footnotes {
            self.guide_text(footnote, scroll, theme.secondary);
        }
        if let Some(block) = &card.examples {
            let bounds = block.bounds.translate(-scroll);
            if theme.high_contrast {
                self.stroke(bounds, 6.0, theme.text);
            } else {
                self.fill(
                    bounds,
                    6.0,
                    D2D1_COLOR_F {
                        a: if theme.dark { 0.13 } else { 0.08 },
                        ..theme.accent
                    },
                );
            }
            self.guide_text(&block.label, scroll, theme.secondary);
            for span in &block.spans {
                self.guide_span(span, scroll, theme);
            }
        }
    }

    pub(crate) fn brand(&self, r: Rect, t: &Theme) {
        let _ = t; // The brand colors are built into the resource.
        let pixels = (r.w / self.pixel).round().max(1.0) as u32;
        let Ok(bitmap) = self
            .graphics
            .brand_bitmaps
            .borrow_mut()
            .get(self.target, pixels)
        else {
            return;
        };
        let size = pixels as f32 * self.pixel;
        let snap = |dip: f32| (dip / self.pixel).round() * self.pixel;
        let dest = native(Rect::new(snap(r.x), snap(r.y), size, size));
        unsafe {
            self.target.DrawBitmap(
                &bitmap,
                Some(&dest),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }

    fn panel(&self, r: Rect, edge: Edge, t: &Theme, hovered: bool) {
        let top = if matches!(edge, Edge::Middle | Edge::Bottom) {
            4.0
        } else {
            0.0
        };
        let bottom = if matches!(edge, Edge::Middle | Edge::Top) {
            4.0
        } else {
            0.0
        };
        let draw = || {
            let extended = Rect::new(r.x, r.y - top, r.w, r.h + top + bottom);
            self.fill(extended, 4.0, if hovered { t.card_hover } else { t.card });
            self.stroke(extended, 4.0, t.card_border);
            if top > 0.0 {
                self.fill(Rect::new(r.x, r.y, r.w, self.pixel), 0.0, t.divider);
            }
        };
        if edge == Edge::Single {
            draw();
        } else {
            self.clip(r, draw);
        }
    }

    fn box_control(&self, r: Rect, t: &Theme, hot: bool, pressed: bool) {
        self.fill(r, 4.0, if hot { t.control_hover } else { t.control });
        if pressed {
            self.fill(r, 4.0, t.press);
        }
        self.stroke(r, 4.0, t.control_border);
        self.fill(
            Rect::new(r.x + 4.0, r.bottom() - self.pixel, r.w - 8.0, self.pixel),
            0.0,
            t.control_bottom,
        );
    }

    pub(crate) fn focus(&self, r: Rect, radius: f32, t: &Theme) {
        self.stroke(r.inset(-3.0), radius + 2.0, t.text);
        self.stroke(r.inset(-3.0 + self.pixel), radius + 1.0, t.backdrop);
    }

    fn scene(&self, v: &View<'_>) {
        let t = v.theme;
        self.brand(Rect::new(16.0, 12.0, 40.0, 40.0), t);
        self.label(
            "融合输入法",
            Rect::new(68.0, 12.0, 160.0, 21.0),
            14.0,
            Face::Strong,
            t.text,
        );
        self.label(
            "中文 · 日语 · 英文",
            Rect::new(68.0, 33.0, 160.0, 18.0),
            12.0,
            Face::Body,
            t.secondary,
        );

        self.clip(v.layout.viewport, || {
            self.label(
                v.page.title(),
                v.layout.title.translate(-v.scroll),
                28.0,
                Face::Strong,
                t.text,
            );
            if let Some(intro) = &v.layout.guide_intro {
                self.guide_text(intro, v.scroll, t.secondary);
            }
            for (i, item) in v.layout.items.iter().enumerate() {
                self.item(item, v, v.hot.card == Some(i));
            }
        });
        for control in &v.layout.controls {
            let target = control.target;
            let bounds = v.layout.visible_position(*control, v.scroll);
            let draw = || {
                self.control(target, bounds, v);
                if v.focus == Some(target) && v.list.is_none() {
                    let radius = if matches!(target, Target::Fuzzy(_)) {
                        16.0
                    } else {
                        4.0
                    };
                    self.focus(bounds, radius, t);
                }
            };
            if matches!(target, Target::Nav(_)) {
                draw();
            } else if bounds.bottom() > 0.0 && bounds.y < v.layout.viewport.bottom() {
                self.clip(v.layout.viewport, draw);
            }
        }
        if let Some((_, thumb)) = v.layout.scrollbar(v.scroll) {
            self.fill(thumb, 2.0, t.track_border);
        }
        if let Some(list) = v.list
            && let Some(popup) = list.geometry(v.layout, v.scroll)
        {
            self.flyout(v, list, &popup);
        }
    }

    fn item(&self, item: &Item, v: &View<'_>, hovered: bool) {
        let t = v.theme;
        let visible = |r: Rect| r.bottom() > 0.0 && r.y < v.layout.viewport.bottom();
        match *item {
            Item::Guide(ref card) => {
                let r = card.bounds.translate(-v.scroll);
                if visible(r) {
                    self.guide_card(card, r, v.scroll, t);
                }
            }
            Item::Heading(label, r) => {
                self.label(label, r.translate(-v.scroll), 14.0, Face::Strong, t.text)
            }
            Item::Card(card, r, side) => {
                let r = r.translate(-v.scroll);
                if !visible(r) {
                    return;
                }
                self.panel(r, card.edge, t, hovered);
                let mut x = r.x
                    + if card.icon.is_none() && card.edge == Edge::Single {
                        16.0
                    } else {
                        52.0
                    };
                if let Some(icon) = card.icon {
                    if icon == Icon::Brand {
                        self.brand(Rect::new(r.x + 16.0, r.center_y() - 24.0, 48.0, 48.0), t);
                        x = r.x + 80.0;
                    } else {
                        self.center(
                            glyph(icon),
                            Rect::new(r.x + 16.0, r.y, 20.0, r.h),
                            20.0,
                            Face::Icon,
                            t.text,
                        );
                    }
                }
                let end = if card.widget == Widget::None {
                    r.right() - 16.0
                } else {
                    side.x - 14.0
                };
                let width = end - x;
                let detail = match card.detail {
                    Detail::Text(s) => s,
                    Detail::Auxiliary if v.auxiliary_loaded => "已导入",
                    Detail::Auxiliary => "未导入时暂用部首",
                    Detail::Version => concat!(
                        "版本 ",
                        env!("CARGO_PKG_VERSION"),
                        " · 中文、日语、英文混打"
                    ),
                    Detail::Dictionary => v.dictionary,
                };
                let title_size = if card.icon == Some(Icon::Brand) {
                    16.0
                } else {
                    TEXT_SIZE
                };
                if detail.is_empty() {
                    self.label(
                        card.title,
                        Rect::new(x, r.y, width, r.h),
                        title_size,
                        Face::Body,
                        t.text,
                    );
                } else {
                    let detail_height = if r.h == 84.0 && card.icon != Some(Icon::Brand) {
                        46.0
                    } else if card.detail == Detail::Dictionary
                        || card.widget == Widget::Dropdown(Dropdown::Scheme)
                        || width < 322.0 && r.h >= 66.0
                    {
                        32.0
                    } else {
                        17.0
                    };
                    let y = r.center_y() - (20.0 + detail_height) / 2.0;
                    let face = if card.icon == Some(Icon::Brand) {
                        Face::Strong
                    } else {
                        Face::Body
                    };
                    self.label(
                        card.title,
                        Rect::new(x, y, width, 20.0),
                        title_size,
                        face,
                        t.text,
                    );
                    let detail_face = if card.detail == Detail::Dictionary {
                        Face::Mono
                    } else {
                        Face::Body
                    };
                    self.text(
                        detail,
                        Rect::new(x, y + 20.0, width, detail_height),
                        DETAIL_SIZE,
                        detail_face,
                        t.secondary,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        detail_height > 17.0,
                    );
                }
                let side = side.translate(-v.scroll);
                match card.widget {
                    Widget::Size => {
                        self.fill(side, 6.0, t.control);
                        self.stroke(side, 6.0, t.control_border);
                    }
                    Widget::Languages => self.text(
                        "中文、日语、英文",
                        side,
                        14.0,
                        Face::Body,
                        t.secondary,
                        DWRITE_TEXT_ALIGNMENT_TRAILING,
                        false,
                    ),
                    Widget::FuzzyAll => {
                        let count = format!("已开 {} / 19 组", fuzzy_count(v.config));
                        self.label(
                            &count,
                            Rect::new(side.x - 12.0, side.y, 90.0, side.h),
                            13.0,
                            Face::Body,
                            t.secondary,
                        );
                    }
                    Widget::Button(action, label) => {
                        let id = Target::Button(action);
                        self.box_control(
                            side,
                            t,
                            v.hot.target == Some(id),
                            v.hot.pressed == Some(id),
                        );
                        self.center(label, side, 14.0, Face::Body, t.text);
                    }
                    _ => {}
                }
            }
            Item::Preview(r) => {
                let r = r.translate(-v.scroll);
                if visible(r) {
                    self.preview(r, v);
                }
            }
            Item::ChipPanel(note, r) => {
                let r = r.translate(-v.scroll);
                if !visible(r) {
                    return;
                }
                self.panel(r, Edge::Single, t, false);
                self.label(
                    note,
                    Rect::new(r.x + 16.0, r.y, r.w - 32.0, 44.0),
                    12.0,
                    Face::Body,
                    t.secondary,
                );
                self.fill(Rect::new(r.x, r.y + 44.0, r.w, self.pixel), 0.0, t.divider);
            }
        }
    }

    fn preview(&self, r: Rect, v: &View<'_>) {
        let t = v.theme;
        self.panel(r, Edge::Bottom, t, false);
        let size = [13.0, 18.0, 21.0, 24.0][Dropdown::CandidateSize.selection(v.config)];
        let w = 84.0 + 8.92 * size;
        let h = 26.0 + size * 2.1;
        let sample = Rect::new(r.x + 52.0, r.center_y() - h / 2.0, w, h);
        self.shadow(sample, 10.0, t);
        self.fill(sample, 10.0, t.flyout);
        self.stroke(sample, 10.0, t.control_border);
        self.label(
            "ronghe",
            Rect::new(sample.x + 10.0, sample.y + 5.0, w - 20.0, size + 4.0),
            size * 0.8,
            Face::Body,
            t.secondary,
        );
        let mut x = sample.x + 10.0;
        for (index, (number, label)) in ["1", "2", "3", "4"]
            .into_iter()
            .zip(["融合", "熔合", "容和", "融"])
            .enumerate()
        {
            let y = sample.bottom() - size - 12.0;
            let number_space = size * 0.48 + 5.0;
            let text_width = size * (if index == 3 { 1.0 } else { 2.0 }) + 1.0;
            self.label(
                number,
                Rect::new(x, y + 1.0, number_space, size + 4.0),
                size * 0.8,
                Face::Body,
                t.secondary,
            );
            self.label(
                label,
                Rect::new(x + number_space, y, text_width, size + 4.0),
                size,
                Face::Body,
                if index == 0 { t.accent } else { t.text },
            );
            x += number_space + text_width + 13.0;
        }
    }

    pub(crate) fn control(&self, target: Target, r: Rect, v: &View<'_>) {
        let t = v.theme;
        let hot = v.hot.target == Some(target);
        let pressed = v.hot.pressed == Some(target);
        let overlay = if pressed { t.press } else { t.hover };
        match target {
            Target::Nav(page) => {
                if hot || page == v.page {
                    self.fill(r, 4.0, overlay);
                }
                if page == v.page {
                    self.fill(Rect::new(r.x, r.center_y() - 8.0, 3.0, 16.0), 1.5, t.accent);
                }
                self.center(
                    glyph(page.icon()),
                    Rect::new(r.x + 12.0, r.y, 16.0, r.h),
                    16.0,
                    Face::Icon,
                    t.text,
                );
                self.label(
                    page.title(),
                    Rect::new(r.x + 42.0, r.y, r.w - 54.0, r.h),
                    14.0,
                    Face::Body,
                    t.text,
                );
            }
            Target::Toggle(check) => {
                let on = check.checked(v.config);
                let enabled = check.enabled(v.config);
                let fade = |c: D2D1_COLOR_F| D2D1_COLOR_F {
                    a: c.a * if enabled { 1.0 } else { 0.4 },
                    ..c
                };
                let track = Rect::new(r.right() - 40.0, r.center_y() - 10.0, 40.0, 20.0);
                let progress = v
                    .slide
                    .filter(|(id, _)| *id == check)
                    .map_or(f32::from(on), |(_, progress)| progress);
                self.label(
                    if on { "开" } else { "关" },
                    Rect::new(r.x, r.y, 18.0, r.h),
                    14.0,
                    Face::Body,
                    fade(t.text),
                );
                let active = if hot && !pressed {
                    t.accent_hover
                } else {
                    t.accent
                };
                self.fill(track, 10.0, fade(mix(color(0, 0.0), active, progress)));
                self.stroke(track, 10.0, fade(mix(t.track_border, active, progress)));
                let diameter = if pressed {
                    15.0
                } else if hot {
                    14.0
                } else {
                    12.0
                };
                let center = track.x + 10.0 + 20.0 * progress;
                self.fill(
                    Rect::new(
                        center - diameter / 2.0,
                        track.center_y() - diameter / 2.0,
                        diameter,
                        diameter,
                    ),
                    diameter / 2.0,
                    fade(mix(t.knob, t.on_accent, progress)),
                );
            }
            Target::Select(dropdown) => {
                self.box_control(r, t, hot, pressed);
                let label = dropdown
                    .choice(dropdown.selection(v.config))
                    .map_or("", |(label, _)| label);
                let label =
                    if dropdown == Dropdown::Auxiliary && label == "小鹤形" && !v.auxiliary_loaded
                    {
                        "小鹤形（暂用部首）"
                    } else {
                        label
                    };
                self.label(
                    label,
                    Rect::new(r.x + 12.0, r.y, r.w - 46.0, r.h),
                    14.0,
                    Face::Body,
                    t.text,
                );
                self.center(
                    "\u{e70d}",
                    Rect::new(r.right() - 28.0, r.y, 16.0, r.h),
                    11.0,
                    Face::Icon,
                    t.secondary,
                );
            }
            Target::Size(i) => {
                let selected = i == Dropdown::CandidateSize.selection(v.config);
                if selected || hot {
                    self.fill(
                        r,
                        4.0,
                        if selected {
                            if hot { t.accent_hover } else { t.accent }
                        } else {
                            overlay
                        },
                    );
                }
                if let Some((label, _)) = Dropdown::CandidateSize.choice(i) {
                    self.center(
                        label,
                        r,
                        14.0,
                        Face::Body,
                        if selected { t.on_accent } else { t.text },
                    );
                }
            }
            Target::Fuzzy(i) => {
                let selected = Check::Fuzzy(i).checked(v.config);
                let fg = if selected { t.on_accent } else { t.text };
                if selected {
                    self.fill(r, 16.0, if hot { t.accent_hover } else { t.accent });
                } else {
                    self.fill(r, 16.0, if hot { t.control_hover } else { t.control });
                    self.stroke(r, 16.0, t.control_border);
                }
                if pressed {
                    self.fill(r, 16.0, overlay);
                }
                let (left, right) = FUZZY_GROUPS[i].split_once('-').unwrap_or(("", ""));
                let left_width = 8.0 * left.len() as f32;
                let right_width = 8.0 * right.len() as f32;
                let content_width =
                    left_width + 19.0 + right_width + if selected { 16.0 } else { 0.0 };
                let mut x = r.x + (r.w - content_width) / 2.0;
                if selected {
                    self.center(
                        glyph(Icon::Check),
                        Rect::new(x, r.y, 12.0, r.h),
                        11.0,
                        Face::Icon,
                        fg,
                    );
                    x += 16.0;
                }
                self.center(
                    left,
                    Rect::new(x, r.y, left_width + 1.0, r.h),
                    13.0,
                    Face::Mono,
                    fg,
                );
                x += left_width;
                self.center(
                    "⇄",
                    Rect::new(x, r.y, 19.0, r.h),
                    12.0,
                    Face::Body,
                    if selected { fg } else { t.tertiary },
                );
                self.center(
                    right,
                    Rect::new(x + 19.0, r.y, right_width + 1.0, r.h),
                    13.0,
                    Face::Mono,
                    fg,
                );
            }
            Target::All(enabled) => {
                self.box_control(r, t, hot, pressed);
                self.center(
                    if enabled { "全开" } else { "全关" },
                    r,
                    14.0,
                    Face::Body,
                    t.text,
                );
            }
            Target::Button(_) => {}
        }
    }

    fn shadow(&self, r: Rect, radius: f32, t: &Theme) {
        for spread in (1..=10).rev() {
            let spread = spread as f32;
            self.fill(
                r.translate(5.0).inset(-spread),
                radius + spread,
                color(0, t.shadow * 0.13),
            );
        }
    }

    fn flyout(&self, v: &View<'_>, list: OpenList, popup: &Flyout) {
        let t = v.theme;
        self.shadow(popup.bounds, 8.0, t);
        self.fill(popup.bounds, 8.0, t.flyout);
        self.stroke(popup.bounds, 8.0, t.control_border);
        if let Some(separator) = popup.separator {
            self.fill(separator, 0.0, t.divider);
        }
        let selected = list.dropdown.selection(v.config);
        for i in popup.start..popup.end {
            let r = popup.row(i);
            if i == selected || list.hovered == Some(i) || list.from_keyboard && i == list.cursor {
                self.fill(r, 4.0, t.hover);
            }
            if i == selected {
                self.fill(Rect::new(r.x, r.center_y() - 7.0, 3.0, 14.0), 1.5, t.accent);
            }
            if list.from_keyboard && i == list.cursor {
                self.focus(r.inset(4.0), 4.0, t);
            }
            if let Some((label, _)) = list.dropdown.choice(i) {
                self.label(
                    label,
                    Rect::new(r.x + 12.0, r.y, r.w - 24.0, r.h),
                    14.0,
                    Face::Body,
                    t.text,
                );
            }
        }
        let count = list.dropdown.choices().count();
        let shown = popup.end - popup.start;
        if shown < count {
            let step = (popup.bounds.h - 16.0) / count as f32;
            let thumb = Rect::new(
                popup.bounds.right() - 5.0,
                popup.bounds.y + 8.0 + step * popup.start as f32,
                2.0,
                step * shown as f32,
            );
            self.fill(thumb, 1.0, t.track_border);
        }
    }
}

pub(crate) fn glyph(icon: Icon) -> &'static str {
    match icon {
        Icon::Keyboard => "\u{e765}",
        Icon::Candidates => "\u{e8a1}",
        Icon::Switch => "\u{e8ab}",
        Icon::Shield => "\u{ea18}",
        Icon::Info => "\u{e946}",
        Icon::Globe => "\u{e774}",
        Icon::Shift => "\u{e752}",
        Icon::Punctuation => "\u{e844}",
        Icon::Shape => "\u{e8c1}",
        Icon::Font => "\u{e8e9}",
        Icon::Check => "\u{e73e}",
        Icon::Document => "\u{e8a5}",
        Icon::Folder => "\u{e8b7}",
        Icon::Brand => "",
    }
}
