use windows::Win32::Foundation::{COLORREF, ERROR_SUCCESS};
use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
use windows::Win32::Graphics::Gdi::{
    COLOR_BTNFACE, COLOR_BTNTEXT, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT,
    COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor, SYS_COLOR_INDEX,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW};
use windows::core::{BOOL, w};

#[derive(Clone, Copy)]
pub(in crate::win) struct Palette {
    pub background: COLORREF,
    pub border: COLORREF,
    pub text: COLORREF,
    pub muted: COLORREF,
    pub disabled: COLORREF,
    pub accent: COLORREF,
    pub accent_text: COLORREF,
    pub accent_muted: COLORREF,
    pub accent_note: COLORREF,
    pub hover: COLORREF,
    pub hover_text: COLORREF,
    pub high_contrast: bool,
}

impl Palette {
    pub fn system() -> Self {
        let mut high_contrast = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        if unsafe {
            SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                high_contrast.cbSize,
                Some((&mut high_contrast as *mut HIGHCONTRASTW).cast()),
                Default::default(),
            )
        }
        .is_ok()
            && high_contrast.dwFlags.contains(HCF_HIGHCONTRASTON)
        {
            return Self::high_contrast();
        }
        Self::standard(system_prefers_dark(), system_accent())
    }

    pub fn standard(dark: bool, accent: COLORREF) -> Self {
        let (background, border, text, muted, hover) = if dark {
            (0x202020, 0x515151, 0xf5f5f5, 0xbfbfbf, 0x353535)
        } else {
            (0xfafafa, 0xc9c9c9, 0x1b1b1b, 0x595959, 0xebebeb)
        };
        let luminance = luminance(accent);
        let black_contrast = (luminance + 0.05) / 0.05;
        let white_contrast = 1.05 / (luminance + 0.05);
        let accent_text = COLORREF(if black_contrast >= white_contrast {
            0
        } else {
            0xffffff
        });
        let softened = blend(accent_text, accent);
        let accent_muted = if contrast(softened, accent) >= 4.5 {
            softened
        } else {
            accent_text
        };
        Self {
            background: COLORREF(background),
            border: COLORREF(border),
            text: COLORREF(text),
            muted: COLORREF(muted),
            disabled: COLORREF(if dark { 0x888888 } else { 0x757575 }),
            accent,
            accent_text,
            accent_muted,
            accent_note: readable_accent_gray(accent, accent_text),
            hover: COLORREF(hover),
            hover_text: COLORREF(text),
            high_contrast: false,
        }
    }

    fn high_contrast() -> Self {
        let system = |index: SYS_COLOR_INDEX| COLORREF(unsafe { GetSysColor(index) });
        let text = system(COLOR_WINDOWTEXT);
        let accent_text = system(COLOR_HIGHLIGHTTEXT);
        Self {
            background: system(COLOR_WINDOW),
            border: text,
            text,
            muted: text,
            disabled: system(COLOR_GRAYTEXT),
            accent: system(COLOR_HIGHLIGHT),
            accent_text,
            accent_muted: accent_text,
            accent_note: accent_text,
            hover: system(COLOR_BTNFACE),
            hover_text: system(COLOR_BTNTEXT),
            high_contrast: true,
        }
    }
}

pub(in crate::win) fn system_prefers_dark() -> bool {
    personalize_is_dark(w!("AppsUseLightTheme"))
}

/// The taskbar and notification area follow the Windows mode, not the app mode.
pub(in crate::win) fn taskbar_prefers_dark() -> bool {
    personalize_is_dark(w!("SystemUsesLightTheme"))
}

fn personalize_is_dark(value: windows::core::PCWSTR) -> bool {
    let mut light = 1u32;
    let mut size = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            value,
            RRF_RT_REG_DWORD,
            None,
            Some((&mut light as *mut u32).cast()),
            Some(&mut size),
        )
    };
    status == ERROR_SUCCESS && light == 0
}

pub(super) fn system_accent() -> COLORREF {
    let mut argb = 0;
    let mut opaque = BOOL(0);
    if unsafe { DwmGetColorizationColor(&mut argb, &mut opaque) }.is_err() {
        return COLORREF(unsafe { GetSysColor(COLOR_HIGHLIGHT) });
    }
    // DWM gives ARGB, whereas GDI uses 0x00BBGGRR.
    COLORREF(((argb & 0xff) << 16) | (argb & 0xff00) | ((argb >> 16) & 0xff))
}

fn blend(text: COLORREF, background: COLORREF) -> COLORREF {
    let channel = |shift: u32| {
        let text = (text.0 >> shift) & 0xff;
        let background = (background.0 >> shift) & 0xff;
        ((text * 4 + background) / 5) << shift
    };
    COLORREF(channel(0) | channel(8) | channel(16))
}

fn luminance(color: COLORREF) -> f64 {
    let channel = |shift: u32| {
        let value = f64::from((color.0 >> shift) & 0xff) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(0) + 0.7152 * channel(8) + 0.0722 * channel(16)
}

fn contrast(a: COLORREF, b: COLORREF) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn readable_accent_gray(accent: COLORREF, text: COLORREF) -> COLORREF {
    let light = text.0 != 0;
    let gray = |offset| {
        let channel = if light { 255 - offset } else { offset };
        COLORREF(channel * 0x010101)
    };
    // Move toward gray while keeping enough contrast for the smaller text.
    let (mut low, mut high) = (0, 0x59u32);
    while low < high {
        let offset = low + (high - low).div_ceil(2);
        if contrast(gray(offset), accent) >= 4.5 {
            low = offset;
        } else {
            high = offset - 1;
        }
    }
    gray(low)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_and_both_themes_keep_text_legible() {
        for dark in [false, true] {
            for accent in [0, 0xffffff, 0x0094fe, 0x776655, 0xd77800] {
                let p = Palette::standard(dark, COLORREF(accent));
                assert!(contrast(p.muted, p.background) >= 4.5);
                assert!(contrast(p.muted, p.hover) >= 4.5);
                assert!(contrast(p.accent_text, p.accent) >= 4.5);
                assert!(contrast(p.accent_muted, p.accent) >= 4.5);
                assert!(contrast(p.accent_note, p.accent) >= 4.5);
                assert_eq!(p.accent_note.0, (p.accent_note.0 & 0xff) * 0x010101);
            }
        }
    }

    #[test]
    fn high_contrast_uses_system_text_and_highlight_colors() {
        let p = Palette::high_contrast();
        assert_eq!(p.background.0, unsafe { GetSysColor(COLOR_WINDOW) });
        assert_eq!(p.muted.0, unsafe { GetSysColor(COLOR_WINDOWTEXT) });
        assert_eq!(p.accent.0, unsafe { GetSysColor(COLOR_HIGHLIGHT) });
        assert_eq!(p.accent_muted.0, unsafe {
            GetSysColor(COLOR_HIGHLIGHTTEXT)
        });
        assert_eq!(p.accent_note, p.accent_text);
    }
}
