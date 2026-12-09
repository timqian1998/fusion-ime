use windows::Win32::Graphics::Direct2D::{D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1RenderTarget};
use windows::core::Result;

use crate::menu::Action;
use crate::menu::flyout::{Content, Element, Group, Hit, Navigation, Panel, Rect, Style, Target};
use crate::settings::{Config, Edit};
use crate::settings_form::{Icon, Page};

use super::super::super::settings_window::{
    layout::{Layout, Rect as PaintRect, Target as SettingTarget},
    paint::{Face, Graphics, Hot, Painter, View as SettingView, glyph},
    theme::{Theme, color},
};
use super::{Slide, toggle};

pub(super) struct View<'a> {
    pub panel: &'a Panel<'a>,
    pub pane: Option<Group>,
    pub config: &'a Config,
    pub dpi: u32,
    pub theme: &'a Theme,
    pub acrylic: bool,
    pub navigation: &'a Navigation,
    pub slides: &'a [Slide],
    pub tooltip: bool,
    pub child_at_left: bool,
}

pub(super) fn draw(graphics: &Graphics, target: &ID2D1RenderTarget, view: View<'_>) -> Result<()> {
    let brush = unsafe { target.CreateSolidColorBrush(&view.theme.text, None)? };
    let pixel = 96.0 / view.dpi as f32;
    let painter = Painter {
        graphics,
        target,
        brush,
        pixel,
    };
    unsafe {
        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        target.BeginDraw();
        target.Clear(Some(&color(0, 0.0)));
    }
    let bounds = to_paint(view.panel.bounds);
    if !view.acrylic {
        painter.fill(bounds, 8.0, view.theme.flyout);
    }
    painter.stroke(bounds, 8.0, view.theme.divider);
    let settings_layout = Layout::new(Page::Input, 0.0, 0.0, graphics, view.config);
    for element in &view.panel.elements {
        draw_element(&painter, &view, &settings_layout, element);
    }
    if view.tooltip
        && view.pane.is_none()
        && let Some(chip) = view.panel.elements.iter().find(|element| {
            matches!(
                element.content,
                Content::Command {
                    target: Target::Chinese,
                    ..
                }
            )
        })
    {
        let tip = PaintRect::new(chip.rect.x, chip.rect.bottom() + 3.0, 116.0, 26.0);
        painter.fill(tip, 4.0, view.theme.flyout);
        painter.stroke(tip, 4.0, view.theme.track_border);
        painter.center("中文始终开启", tip, 12.0, Face::Body, view.theme.text);
    }
    unsafe { target.EndDraw(None, None) }
}

fn draw_element(
    painter: &Painter<'_>,
    view: &View<'_>,
    settings_layout: &Layout,
    element: &Element<'_>,
) {
    let theme = view.theme;
    let rect = to_paint(element.rect);
    let hit = element.hit(view.pane);
    let hovered = hit.is_some() && hit == view.navigation.hover;
    let pressed = hit.is_some() && hit == view.navigation.pressed;
    let hot = hit.is_some_and(|hit| !hit.disabled && (hovered || pressed));
    let overlay = if pressed { theme.press } else { theme.hover };
    let radius = match &element.content {
        Content::Header { subtitle } => {
            painter.brand(PaintRect::new(16.0, rect.y + 11.0, 32.0, 32.0), theme);
            painter.label(
                "融合输入法",
                PaintRect::new(60.0, rect.y + 9.0, 224.0, 20.0),
                14.0,
                Face::Strong,
                theme.text,
            );
            painter.label(
                subtitle,
                PaintRect::new(60.0, rect.y + 29.0, 224.0, 18.0),
                12.0,
                Face::Body,
                theme.secondary,
            );
            return;
        }
        Content::Status(text) => {
            let background = PaintRect::new(12.0, rect.y + 2.0, 276.0, 36.0);
            painter.fill(background, 4.0, theme.control);
            painter.center(
                "\u{e7ba}",
                PaintRect::new(16.0, rect.y, 16.0, rect.h),
                14.0,
                Face::Icon,
                theme.secondary,
            );
            painter.text(
                text,
                PaintRect::new(40.0, rect.y + 2.0, 188.0, 36.0),
                12.0,
                Face::Body,
                theme.secondary,
                windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_LEADING,
                true,
            );
            return;
        }
        Content::SegmentTrack => {
            painter.fill(rect, 6.0, theme.control);
            painter.stroke(rect, 6.0, theme.control_border);
            return;
        }
        Content::LanguageLabel => {
            painter.label("语言", rect, 12.0, Face::Body, theme.secondary);
            return;
        }
        Content::Separator => {
            painter.fill(rect, 0.0, theme.divider);
            return;
        }
        Content::Group(group, label, detail) => {
            let open = view.navigation.open == Some(*group);
            if open || hot {
                painter.fill(rect, 4.0, overlay);
            }
            row_icon(
                painter,
                rect,
                match group {
                    Group::Scheme => glyph(Icon::Keyboard),
                    Group::Dictionary => glyph(Icon::Folder),
                },
                theme.text,
            );
            painter.label(label, row_label(rect, 148.0), 14.0, Face::Body, theme.text);
            if !detail.is_empty() {
                painter.label(
                    detail,
                    PaintRect::new(rect.right() - 120.0, rect.y, 94.0, rect.h),
                    13.0,
                    Face::Body,
                    theme.secondary,
                );
            }
            let chevron = if open && view.child_at_left {
                "\u{e76b}"
            } else {
                "\u{e76c}"
            };
            painter.center(
                chevron,
                PaintRect::new(rect.right() - 24.0, rect.y, 12.0, rect.h),
                12.0,
                Face::Icon,
                theme.secondary,
            );
            4.0
        }
        Content::Command {
            target,
            entry,
            style,
        } => match style {
            Style::Mode => {
                if entry.checked || hot {
                    painter.fill(
                        rect,
                        4.0,
                        if entry.checked { theme.accent } else { overlay },
                    );
                }
                painter.center(
                    entry.text,
                    rect,
                    13.0,
                    Face::Body,
                    if entry.checked {
                        theme.on_accent
                    } else {
                        theme.text
                    },
                );
                4.0
            }
            Style::Language => {
                let selected = entry.checked && !entry.disabled;
                let background = if selected {
                    if hot {
                        theme.accent_hover
                    } else {
                        theme.accent
                    }
                } else if hot {
                    theme.control_hover
                } else {
                    theme.control
                };
                painter.fill(rect, 14.0, background);
                if !selected {
                    painter.stroke(rect, 14.0, theme.control_border);
                }
                let foreground = if entry.disabled {
                    theme.tertiary
                } else if selected {
                    theme.on_accent
                } else {
                    theme.text
                };
                let label = if entry.checked {
                    format!("✓ {}", entry.text)
                } else {
                    entry.text.to_owned()
                };
                painter.center(&label, rect, 13.0, Face::Body, foreground);
                14.0
            }
            Style::Retry => {
                painter.fill(
                    rect,
                    4.0,
                    if hot {
                        theme.control_hover
                    } else {
                        theme.control
                    },
                );
                painter.stroke(rect, 4.0, theme.control_border);
                painter.center(entry.text, rect, 12.0, Face::Body, theme.text);
                4.0
            }
            Style::Row => {
                let Target::Command(action) = *target else {
                    return;
                };
                let hit = hit.expect("command hit");
                if hot || entry.radio {
                    painter.fill(rect, 4.0, overlay);
                }
                if entry.radio {
                    painter.fill(
                        PaintRect::new(rect.x, rect.center_y() - 8.0, 3.0, 16.0),
                        1.5,
                        theme.accent,
                    );
                }
                draw_command(
                    painter,
                    view,
                    settings_layout,
                    hit,
                    rect,
                    action,
                    entry.text,
                );
                4.0
            }
        },
    };
    if let Some(hit) = hit {
        if Some(hit) == view.navigation.focus {
            painter.focus(rect.inset(3.0), radius, theme);
        } else if hot && theme.high_contrast {
            painter.stroke(rect, radius, theme.accent);
        }
    }
}

fn draw_command(
    painter: &Painter<'_>,
    view: &View<'_>,
    layout: &Layout,
    hit: Hit,
    rect: PaintRect,
    action: Action,
    text: &str,
) {
    let theme = view.theme;
    let foreground = if hit.disabled {
        theme.tertiary
    } else if action == Action::ClearMemory && !theme.high_contrast {
        color(if theme.dark { 0xff99a4 } else { 0xc42b1c }, 1.0)
    } else {
        theme.text
    };
    let (icon, caption) = match action {
        Action::Edit(Edit::ToggleAutocorrect) => (glyph(Icon::Check), ""),
        Action::Edit(Edit::ToggleIncognito) => (glyph(Icon::Shield), ""),
        Action::OpenSettingsWindow if view.pane.is_none() => ("\u{e713}", "全部选项"),
        Action::OpenSettingsWindow => ("", "在设置里"),
        Action::About => (glyph(Icon::Info), ""),
        _ => ("", ""),
    };
    if !icon.is_empty() {
        row_icon(painter, rect, icon, foreground);
    }
    let label = if view.pane.is_none() {
        row_label(rect, 162.0)
    } else {
        PaintRect::new(
            rect.x + 12.0,
            rect.y,
            rect.w - if caption.is_empty() { 24.0 } else { 90.0 },
            rect.h,
        )
    };
    painter.label(text, label, 14.0, Face::Body, foreground);
    if !caption.is_empty() {
        let width = if view.pane.is_some() { 48.0 } else { 52.0 };
        painter.label(
            caption,
            PaintRect::new(rect.right() - 12.0 - width, rect.y, width, rect.h),
            12.0,
            Face::Body,
            theme.tertiary,
        );
    }
    if let Some(check) = toggle(action) {
        let target = SettingTarget::Toggle(check);
        let hot = Hot {
            target: (view.navigation.hover == Some(hit)).then_some(target),
            pressed: (view.navigation.pressed == Some(hit)).then_some(target),
            card: None,
        };
        let settings = SettingView {
            dpi: view.dpi,
            mica: view.acrylic,
            theme,
            page: Page::Input,
            layout,
            config: view.config,
            scroll: 0.0,
            hot,
            focus: None,
            list: None,
            slide: view
                .slides
                .iter()
                .find(|slide| slide.check == check)
                .map(|slide| (check, slide.value())),
            auxiliary_loaded: false,
            dictionary: "",
        };
        let right = rect.right() - 12.0;
        // Use the settings toggle and clip the separate on/off label it draws for settings rows.
        painter.clip(PaintRect::new(right - 41.0, rect.y, 42.0, rect.h), || {
            painter.control(
                target,
                PaintRect::new(right - 66.0, rect.y, 66.0, rect.h),
                &settings,
            );
        });
    }
}

fn row_label(rect: PaintRect, width: f32) -> PaintRect {
    PaintRect::new(rect.x + 36.0, rect.y, width, rect.h)
}

fn row_icon(
    painter: &Painter<'_>,
    rect: PaintRect,
    icon: &str,
    color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F,
) {
    painter.center(
        icon,
        PaintRect::new(rect.x + 8.0, rect.y, 16.0, rect.h),
        16.0,
        Face::Icon,
        color,
    );
}

fn to_paint(rect: Rect) -> PaintRect {
    PaintRect::new(rect.x, rect.y, rect.w, rect.h)
}
