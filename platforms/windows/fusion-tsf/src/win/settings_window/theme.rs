use std::ptr;

use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
use windows::core::BOOL;

use super::super::popup::theme::{Palette, system_prefers_dark};

pub fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let channel = |shift: u32| ((rgb >> shift) & 0xff) as f32 / 255.0;
    D2D1_COLOR_F {
        r: channel(16),
        g: channel(8),
        b: channel(0),
        a,
    }
}

pub struct Theme {
    pub dark: bool,
    pub high_contrast: bool,
    pub backdrop: D2D1_COLOR_F,
    pub text: D2D1_COLOR_F,
    pub secondary: D2D1_COLOR_F,
    pub tertiary: D2D1_COLOR_F,
    pub card: D2D1_COLOR_F,
    pub card_hover: D2D1_COLOR_F,
    pub card_border: D2D1_COLOR_F,
    pub control: D2D1_COLOR_F,
    pub control_hover: D2D1_COLOR_F,
    pub control_border: D2D1_COLOR_F,
    pub control_bottom: D2D1_COLOR_F,
    pub hover: D2D1_COLOR_F,
    pub press: D2D1_COLOR_F,
    pub accent: D2D1_COLOR_F,
    pub accent_hover: D2D1_COLOR_F,
    pub on_accent: D2D1_COLOR_F,
    pub track_border: D2D1_COLOR_F,
    pub knob: D2D1_COLOR_F,
    pub divider: D2D1_COLOR_F,
    pub flyout: D2D1_COLOR_F,
    pub shadow: f32,
}

impl Theme {
    pub fn standard(dark: bool) -> Self {
        let foreground = if dark { 0xffffff } else { 0 };
        let subtle = |light, dark_alpha| color(foreground, if dark { dark_alpha } else { light });
        Self {
            dark,
            high_contrast: false,
            backdrop: color(if dark { 0x202020 } else { 0xf3f3f3 }, 1.0),
            text: color(if dark { 0xffffff } else { 0x1a1a1a }, 1.0),
            secondary: color(if dark { 0xcfcfcf } else { 0x5d5d5d }, 1.0),
            tertiary: color(if dark { 0x9a9a9a } else { 0x8a8a8a }, 1.0),
            card: color(0xffffff, if dark { 0.05 } else { 0.72 }),
            card_hover: if dark {
                color(0xffffff, 0.08)
            } else {
                color(0xf9f9f9, 0.9)
            },
            card_border: color(0, if dark { 0.20 } else { 0.06 }),
            control: color(0xffffff, if dark { 0.06 } else { 0.75 }),
            control_hover: if dark {
                color(0xffffff, 0.08)
            } else {
                color(0xf9f9f9, 0.60)
            },
            control_border: subtle(0.07, 0.07),
            control_bottom: subtle(0.16, 0.09),
            hover: subtle(0.04, 0.06),
            press: subtle(0.025, 0.04),
            accent: color(if dark { 0x60cdff } else { 0x005fb8 }, 1.0),
            accent_hover: color(if dark { 0x5bbfee } else { 0x1a6fc0 }, 1.0),
            on_accent: color(if dark { 0 } else { 0xffffff }, 1.0),
            track_border: subtle(0.55, 0.60),
            knob: subtle(0.60, 0.78),
            divider: subtle(0.07, 0.08),
            flyout: color(if dark { 0x2c2c2c } else { 0xf9f9f9 }, 1.0),
            shadow: if dark { 0.30 } else { 0.14 },
        }
    }

    pub(super) fn high_contrast(system: Palette) -> Self {
        let mut theme = Self::standard(false);
        let rgb = |c: windows::Win32::Foundation::COLORREF| {
            color(
                ((c.0 & 0xff) << 16) | (c.0 & 0xff00) | ((c.0 >> 16) & 0xff),
                1.0,
            )
        };
        theme.high_contrast = true;
        theme.backdrop = rgb(system.background);
        theme.text = rgb(system.text);
        theme.secondary = theme.text;
        theme.tertiary = rgb(system.disabled);
        theme.card = theme.backdrop;
        theme.card_hover = theme.backdrop;
        theme.card_border = theme.text;
        theme.control = theme.backdrop;
        theme.control_hover = theme.backdrop;
        theme.control_border = theme.text;
        theme.control_bottom = theme.text;
        theme.hover = theme.backdrop;
        theme.press = theme.backdrop;
        theme.accent = rgb(system.accent);
        theme.accent_hover = theme.accent;
        theme.on_accent = rgb(system.accent_text);
        theme.track_border = theme.text;
        theme.knob = theme.text;
        theme.divider = theme.text;
        theme.flyout = theme.backdrop;
        theme.shadow = 0.0;
        theme
    }

    pub fn system() -> Self {
        let system = Palette::system();
        if system.high_contrast {
            return Self::high_contrast(system);
        }
        let mut theme = Self::standard(system_prefers_dark());
        if let Ok(accent) = UISettings::new().and_then(|settings| {
            settings.GetColorValue(if theme.dark {
                UIColorType::AccentLight2
            } else {
                UIColorType::AccentDark1
            })
        }) {
            let rgb =
                (u32::from(accent.R) << 16) | (u32::from(accent.G) << 8) | u32::from(accent.B);
            theme.accent = color(rgb, 1.0);
            theme.accent_hover = mix(theme.accent, theme.on_accent, 0.1);
        }
        theme
    }

    pub fn apply_frame(&self, hwnd: HWND) -> bool {
        let dark = BOOL::from(self.dark);
        let material = if self.high_contrast {
            DWMSBT_NONE
        } else {
            DWMSBT_MAINWINDOW
        };
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                ptr::from_ref(&dark).cast(),
                size_of_val(&dark) as u32,
            );
            let backdrop = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                ptr::from_ref(&material).cast(),
                size_of_val(&material) as u32,
            );
            let mica = !self.high_contrast && backdrop.is_ok();
            let margin = if mica { -1 } else { 0 };
            DwmExtendFrameIntoClientArea(
                hwnd,
                &MARGINS {
                    cxLeftWidth: margin,
                    cxRightWidth: margin,
                    cyTopHeight: margin,
                    cyBottomHeight: margin,
                },
            )
            .is_ok()
                && mica
        }
    }
}

pub fn mix(from: D2D1_COLOR_F, to: D2D1_COLOR_F, progress: f32) -> D2D1_COLOR_F {
    let lerp = |a, b| a + (b - a) * progress;
    D2D1_COLOR_F {
        r: lerp(from.r, to.r),
        g: lerp(from.g, to.g),
        b: lerp(from.b, to.b),
        a: lerp(from.a, to.a),
    }
}

pub fn animations_enabled() -> bool {
    let mut enabled = BOOL(1);
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(ptr::from_mut(&mut enabled).cast()),
            Default::default(),
        )
    };
    enabled.as_bool()
}
