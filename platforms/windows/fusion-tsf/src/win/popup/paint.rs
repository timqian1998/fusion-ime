use std::ffi::{c_char, c_void};
use std::rc::Rc;

use fusion_core::{Candidate, Engine, Language};
use windows::Win32::Foundation::{COLORREF, E_FAIL, LPARAM, RECT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::SystemParametersInfoForDpi;
use windows::Win32::UI::WindowsAndMessaging::{NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS};
use windows::core::Result;

use super::super::boundary;
use super::geometry::{CandidateRows, composition_has_note_row, stable_width};
use super::shapes::{GdiPlus, Shapes};
use super::theme::Palette;
use crate::candidate_display::{Note, candidate_note, forced_label};
use crate::reading::ellipsize_head;
use crate::settings::{CandidateSize, KeySettings};
use fusion_session::{Page, candidate_shape_note};

use crate::state::State;

impl CandidateSize {
    fn quarters(self) -> i32 {
        match self {
            Self::Small => 4,
            Self::Medium => 6,
            Self::Large => 7,
            Self::ExtraLarge => 8,
        }
    }

    pub(super) fn pixels(self, dpi: u32, px: i32) -> i32 {
        (dpi as i32 * px * self.quarters() + 192) / 384
    }

    fn font_height(self, base: i32) -> i32 {
        base.signum() * ((base.abs() * self.quarters() + 2) / 4).max(1)
    }
}

struct Font(HGDIOBJ, bool);

impl Font {
    fn new(logical: &LOGFONTW) -> Self {
        let font = unsafe { CreateFontIndirectW(logical) };
        if font.0.is_null() {
            Self(unsafe { GetStockObject(DEFAULT_GUI_FONT) }, false)
        } else {
            Self(HGDIOBJ(font.0), true)
        }
    }

    fn height(&self, dc: HDC) -> i32 {
        let mut metrics = TEXTMETRICW::default();
        unsafe {
            let previous = SelectObject(dc, self.0);
            let _ = GetTextMetricsW(dc, &mut metrics);
            SelectObject(dc, previous);
        }
        metrics.tmHeight
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        if self.1 {
            unsafe {
                let _ = DeleteObject(self.0);
            }
        }
    }
}

fn configure_font(logical: &mut LOGFONTW, name: &str, charset: FONT_CHARSET) {
    logical.lfFaceName = [0; 32];
    for (slot, unit) in logical.lfFaceName.iter_mut().zip(name.encode_utf16()) {
        *slot = unit;
    }
    logical.lfCharSet = charset;
}

unsafe extern "system" fn font_found(
    _: *const LOGFONTW,
    _: *const TEXTMETRICW,
    _: u32,
    found: LPARAM,
) -> i32 {
    boundary("candidate-font-enumeration", || {
        unsafe { *(found.0 as *mut bool) = true };
        Ok(0)
    })
    .unwrap_or(0)
}

pub(super) struct Fonts {
    pub dpi: u32,
    pub size: CandidateSize,
    pub predicting: bool,
    chinese: Font,
    japanese: Font,
    latin: Font,
    small_chinese: Font,
    small_latin: Font,
    note_chinese: Font,
    note_japanese: Font,
    line: i32,
    small_line: i32,
    note_line: i32,
    chinese_pair: i32,
    digit: i32,
}

impl Fonts {
    #[cfg(test)]
    pub fn new(dc: HDC, dpi: u32, size: CandidateSize) -> Self {
        Self::for_popup(dc, dpi, size, false)
    }

    pub fn for_popup(dc: HDC, dpi: u32, size: CandidateSize, predicting: bool) -> Self {
        let mut metrics = NONCLIENTMETRICSW {
            cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        let mut logical = if unsafe {
            SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS.0,
                metrics.cbSize,
                Some((&mut metrics as *mut NONCLIENTMETRICSW).cast()),
                0,
                dpi,
            )
        }
        .is_ok()
        {
            metrics.lfMessageFont
        } else {
            LOGFONTW {
                lfHeight: -CandidateSize::Small.pixels(dpi, 12),
                ..Default::default()
            }
        };
        // The system message font provides the size. Each script has its own face.
        let mut japanese = "Yu Gothic UI";
        configure_font(&mut logical, japanese, DEFAULT_CHARSET);
        let mut found = false;
        unsafe {
            EnumFontFamiliesExW(
                dc,
                &logical,
                Some(font_found),
                LPARAM((&mut found as *mut bool) as isize),
                0,
            );
        }
        if !found {
            japanese = "Meiryo UI";
        }
        let height = logical.lfHeight;
        let height = if height == 0 {
            -CandidateSize::Small.pixels(dpi, 12)
        } else {
            height
        };
        let small_height =
            height.signum() * (height.abs() - CandidateSize::Small.pixels(dpi, 2)).max(1);
        let height = size.font_height(height);
        let small_height = size.font_height(small_height);
        let note_height = note_font_height(height, dpi, predicting);
        let mut make = |name, charset, height| {
            configure_font(&mut logical, name, charset);
            logical.lfHeight = height;
            Font::new(&logical)
        };
        let chinese = make("Microsoft YaHei UI", GB2312_CHARSET, height);
        let japanese_font = make(japanese, SHIFTJIS_CHARSET, height);
        let latin = make("Segoe UI", DEFAULT_CHARSET, height);
        let small_chinese = make("Microsoft YaHei UI", GB2312_CHARSET, small_height);
        let small_latin = make("Segoe UI", DEFAULT_CHARSET, small_height);
        let note_chinese = make("Microsoft YaHei UI", GB2312_CHARSET, note_height);
        let note_japanese = make(japanese, SHIFTJIS_CHARSET, note_height);
        let line = chinese
            .height(dc)
            .max(japanese_font.height(dc))
            .max(latin.height(dc));
        let small_line = small_chinese.height(dc).max(small_latin.height(dc));
        let note_line = note_chinese.height(dc).max(note_japanese.height(dc));
        let chinese_pair = Run::new(dc, &chinese, "你好").width;
        let digit = Run::new(dc, &small_latin, "9").width;
        Self {
            dpi,
            size,
            predicting,
            chinese,
            japanese: japanese_font,
            latin,
            small_chinese,
            small_latin,
            note_chinese,
            note_japanese,
            line,
            small_line,
            note_line,
            chinese_pair,
            digit,
        }
    }

    fn px(&self, value: i32) -> i32 {
        self.size.pixels(self.dpi, value)
    }

    pub fn note_gap(&self) -> i32 {
        if self.predicting {
            self.px(1)
        } else {
            CandidateSize::Small.pixels(self.dpi, 1)
        }
    }

    fn starting_width(&self, spacing: Spacing, margin: i32) -> i32 {
        let count = 9;
        count * (self.chinese_pair + self.digit + spacing.padding * 2 + spacing.gap)
            + (count - 1) * spacing.gutter
            + margin * 2
    }

    fn candidate(&self, language: Language) -> &Font {
        match language {
            Language::Chinese => &self.chinese,
            Language::Japanese => &self.japanese,
            Language::English | Language::Other => &self.latin,
        }
    }

    fn note(&self, kana: bool) -> &Font {
        if kana {
            &self.note_japanese
        } else {
            &self.note_chinese
        }
    }

    #[cfg(test)]
    pub fn font_heights(&self) -> (i32, i32) {
        let height = |font: &Font| {
            let mut logical = LOGFONTW::default();
            assert!(
                unsafe {
                    GetObjectW(
                        font.0,
                        size_of::<LOGFONTW>() as i32,
                        Some((&mut logical as *mut LOGFONTW).cast()),
                    )
                } > 0
            );
            logical.lfHeight.abs()
        };
        (height(&self.chinese), height(&self.note_chinese))
    }
}

fn note_font_height(candidate: i32, dpi: u32, predicting: bool) -> i32 {
    let (tenths, minimum) = if predicting { (7, 11) } else { (6, 10) };
    let minimum = CandidateSize::Small.pixels(dpi, minimum);
    candidate.signum() * ((candidate.abs() * tenths + 5) / 10).max(minimum)
}

struct Run {
    text: Vec<u16>,
    width: i32,
}

impl Run {
    fn new(dc: HDC, font: &Font, text: &str) -> Self {
        let text: Vec<u16> = text.encode_utf16().collect();
        let width = text_width(dc, font, &text);
        Self { text, width }
    }

    fn draw(&self, dc: HDC, font: &Font, mut area: RECT, flags: DRAW_TEXT_FORMAT) {
        if self.text.is_empty() || area.left >= area.right {
            return;
        }
        let mut text = self.text.clone();
        unsafe {
            let previous = SelectObject(dc, font.0);
            DrawTextW(
                dc,
                &mut text,
                &mut area,
                DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | flags,
            );
            SelectObject(dc, previous);
        }
    }
}

fn text_width(dc: HDC, font: &Font, text: &[u16]) -> i32 {
    let mut extent = SIZE::default();
    if !text.is_empty() {
        unsafe {
            let previous = SelectObject(dc, font.0);
            let _ = GetTextExtentPoint32W(dc, text, &mut extent);
            SelectObject(dc, previous);
        }
    }
    extent.cx
}

// Use the combined Windows ICU library, which can be called without COM initialization.
#[link(name = "icu", kind = "raw-dylib")]
unsafe extern "C" {
    fn ubrk_open(
        kind: i32,
        locale: *const c_char,
        text: *const u16,
        length: i32,
        status: *mut i32,
    ) -> *mut c_void;
    fn ubrk_next(iterator: *mut c_void) -> i32;
    fn ubrk_close(iterator: *mut c_void);
}

fn grapheme_breaks(text: &[u16]) -> Vec<usize> {
    const UBRK_CHARACTER: i32 = 0;
    let mut breaks = Vec::new();
    let Ok(length) = i32::try_from(text.len()) else {
        return breaks;
    };
    let mut status = 0;
    // ICU borrows the UTF-16 text until the iterator is closed below.
    let iterator = unsafe {
        ubrk_open(
            UBRK_CHARACTER,
            c"root".as_ptr(),
            text.as_ptr(),
            length,
            &mut status,
        )
    };
    if iterator.is_null() {
        return breaks;
    }
    if status <= 0 {
        loop {
            let offset = unsafe { ubrk_next(iterator) };
            if offset <= 0 || offset >= length {
                break;
            }
            breaks.push(offset as usize);
        }
    }
    unsafe { ubrk_close(iterator) };
    breaks
}

#[derive(Clone, Copy)]
pub(in crate::win) struct Content<'a> {
    pub reading: &'a str,
    pub composition_full: bool,
    pub forced: Option<Language>,
    pub candidates: &'a [Candidate],
    pub page: Page,
    pub japanese: bool,
    pub note_engine: Option<&'a Engine<'a>>,
}

impl Content<'_> {
    pub(super) fn is_predicting(self) -> bool {
        self.candidates.first().is_some_and(|candidate| {
            candidate.source == fusion_core::CandidateSource::AfterCommitPrediction
        })
    }
}

impl<'a> From<&'a State> for Content<'a> {
    fn from(state: &'a State) -> Self {
        Self {
            reading: if state.is_predicting() {
                "联想"
            } else {
                &state.reading
            },
            composition_full: state.is_composition_full(),
            forced: state.forced_language(),
            candidates: state.candidates(),
            page: state.page(),
            japanese: KeySettings::default().japanese,
            note_engine: None,
        }
    }
}

struct Pager {
    number: Run,
    arrow_width: i32,
    page: Page,
}

impl Pager {
    fn width(&self, gap: i32) -> i32 {
        self.number.width + 2 * (self.arrow_width + gap)
    }

    fn areas(&self, header: RECT, gap: i32) -> [RECT; 3] {
        let number_right = header.right - self.arrow_width - gap;
        let number_left = number_right - self.number.width;
        [
            RECT {
                left: (number_left - gap - self.arrow_width).max(header.left),
                right: number_left - gap,
                ..header
            },
            RECT {
                left: number_left.max(header.left),
                right: number_right,
                ..header
            },
            RECT {
                left: (header.right - self.arrow_width).max(header.left),
                ..header
            },
        ]
    }

    fn arrows(&self, shapes: &Shapes<'_>, header: RECT, gap: i32, palette: Palette) -> Result<()> {
        let [previous, _, next] = self.areas(header, gap);
        for (area, next, enabled) in [
            (previous, false, self.page.has_previous),
            (next, true, self.page.has_next),
        ] {
            let color = if enabled {
                palette.text
            } else {
                palette.disabled
            };
            shapes.chevron(area, next, color)?;
        }
        Ok(())
    }
}

struct Item {
    cell: RECT,
    number: Run,
    text: Run,
    note: Run,
    kana: bool,
    language: Language,
}

impl Item {
    fn width(&self, spacing: Spacing) -> i32 {
        spacing.cell_width(self.number.width, self.text.width, self.note.width)
    }
}

#[derive(Clone, Copy)]
struct Spacing {
    padding: i32,
    gap: i32,
    gutter: i32,
}

impl Spacing {
    fn cell_width(self, number: i32, text: i32, note: i32) -> i32 {
        self.padding * 2 + number + self.gap + text.max(note)
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct LayoutHistory {
    pub width: i32,
    prediction_notes: bool,
}

pub(super) struct Layout {
    pub width: i32,
    pub height: i32,
    pub generation: u64,
    pub fonts: Rc<Fonts>,
    reading: Run,
    hint: Option<Run>,
    status: Option<Run>,
    forced: Run,
    pager: Option<Pager>,
    margin: i32,
    spacing: Spacing,
    rows: CandidateRows,
    items: Vec<Item>,
    /// After-commit predictions: Space and Enter pass through, so no item is preselected.
    predicting: bool,
}

impl Layout {
    pub fn hint(dc: HDC, fonts: Rc<Fonts>, label: &str, max_width: i32) -> Self {
        let hint = Run::new(dc, &fonts.chinese, label);
        let padding = fonts.px(8);
        Self {
            width: (hint.width + 2 * padding).min(max_width),
            height: fonts.line + 2 * padding,
            generation: 0,
            reading: Run::new(dc, &fonts.small_latin, ""),
            forced: Run::new(dc, &fonts.small_chinese, ""),
            hint: Some(hint),
            status: None,
            fonts,
            pager: None,
            margin: 0,
            spacing: Spacing {
                padding: 0,
                gap: 0,
                gutter: 0,
            },
            rows: CandidateRows::default(),
            items: Vec::new(),
            predicting: false,
        }
    }

    pub fn new(
        dc: HDC,
        fonts: Rc<Fonts>,
        max_width: i32,
        previous: LayoutHistory,
        content: Content<'_>,
        generation: u64,
    ) -> Self {
        let predicting = content.is_predicting();
        let reading_font = if predicting {
            &fonts.small_chinese
        } else {
            &fonts.small_latin
        };
        let reading = Run::new(dc, reading_font, content.reading);
        let status = content
            .composition_full
            .then(|| Run::new(dc, &fonts.small_chinese, "已到长度上限，请先选字"));
        let forced = Run::new(dc, &fonts.small_chinese, forced_label(content.forced));
        let pager = (content.page.has_previous || content.page.has_next).then(|| Pager {
            number: Run::new(
                dc,
                &fonts.small_latin,
                &(content.page.index + 1).to_string(),
            ),
            arrow_width: (fonts.small_line + 1) / 2,
            page: content.page,
        });
        let mut items: Vec<_> = content
            .candidates
            .iter()
            .enumerate()
            .map(|(index, candidate)| {
                let shape_note;
                let (kana, note) = match candidate_note(candidate) {
                    Some(Note::Kana(note)) => (true, note),
                    Some(Note::Loanword(note)) => (false, note),
                    None => {
                        shape_note = content
                            .note_engine
                            .and_then(|engine| candidate_shape_note(engine, candidate));
                        (false, shape_note.as_deref().unwrap_or_default())
                    }
                };
                Item {
                    cell: RECT::default(),
                    number: Run::new(dc, &fonts.small_latin, &(index + 1).to_string()),
                    text: Run::new(dc, fonts.candidate(candidate.language), &candidate.text),
                    note: Run::new(dc, fonts.note(kana), note),
                    kana,
                    language: candidate.language,
                }
            })
            .collect();
        let margin = fonts.px(6);
        let mut spacing = Spacing {
            padding: fonts.px(9),
            gap: fonts.px(6),
            gutter: fonts.px(2),
        };
        let starting_width = fonts.starting_width(spacing, margin);
        let row_width = |spacing: Spacing| {
            items.iter().map(|item| item.width(spacing)).sum::<i32>()
                + spacing.gutter * items.len().saturating_sub(1) as i32
        };
        if row_width(spacing) + 2 * margin > max_width {
            spacing = Spacing {
                padding: fonts.px(3),
                gap: fonts.px(3),
                gutter: 0,
            };
        }
        let status_width = forced.width
            + pager.as_ref().map_or(0, |pager| {
                pager.width(spacing.gap) + if forced.width > 0 { spacing.gap } else { 0 }
            });
        let header_width = reading.width
            + status_width
            + if status_width > 0 {
                fonts.px(20)
            } else {
                spacing.gap
            }
            + spacing.padding * 2;
        let needed_width = (row_width(spacing).max(header_width) + 2 * margin)
            .max(
                status
                    .as_ref()
                    .map_or(0, |status| status.width + 2 * (margin + spacing.padding)),
            )
            .max(starting_width);
        let width = stable_width(needed_width, previous.width, max_width);
        let top = margin + fonts.small_line * (1 + i32::from(status.is_some())) + fonts.px(4);
        let show_notes = if predicting {
            previous.prediction_notes || items.iter().any(|item| !item.note.text.is_empty())
        } else {
            composition_has_note_row(content.japanese, content.note_engine.is_some())
        };
        let rows = CandidateRows::new(
            fonts.line,
            fonts.note_line,
            fonts.note_gap(),
            fonts.px(8),
            show_notes,
        );
        let bottom = top + rows.height();
        let mut left = margin;
        let mut widths: Vec<i32> = items.iter().map(|item| item.width(spacing)).collect();
        let available =
            (width - 2 * margin - spacing.gutter * items.len().saturating_sub(1) as i32).max(0);
        fit_widths(&mut widths, available);
        for (item, width) in items.iter_mut().zip(widths) {
            item.cell = RECT {
                left,
                top,
                right: left + width,
                bottom,
            };
            left += width + spacing.gutter;
        }
        let mut layout = Self {
            width,
            height: bottom + margin,
            generation,
            fonts,
            reading,
            hint: None,
            status,
            forced,
            pager,
            margin,
            spacing,
            rows,
            items,
            predicting,
        };
        let area = layout.reading_area();
        if !predicting
            && let Some((text, width)) = ellipsize_head(
                &layout.reading.text,
                layout.reading.width,
                area.right - area.left,
                grapheme_breaks,
                |text| text_width(dc, &layout.fonts.small_latin, text),
            )
        {
            layout.reading = Run { text, width };
        }
        layout
    }

    pub fn history(&self) -> LayoutHistory {
        LayoutHistory {
            width: self.width,
            prediction_notes: self.predicting && self.rows.show_notes,
        }
    }

    #[cfg(test)]
    pub fn has_note_row(&self) -> bool {
        self.rows.show_notes
    }

    pub fn hit(&self, point: LPARAM) -> Option<usize> {
        let x = i32::from(point.0 as i16);
        let y = i32::from((point.0 >> 16) as i16);
        self.items.iter().position(|item| {
            (item.cell.left..item.cell.right).contains(&x)
                && (item.cell.top..item.cell.bottom).contains(&y)
        })
    }

    pub fn corner_diameter(&self) -> i32 {
        self.fonts.px(16).min(self.width).min(self.height)
    }

    #[cfg(test)]
    pub fn displayed_reading(&self) -> String {
        String::from_utf16(&self.reading.text).unwrap()
    }

    #[cfg(test)]
    pub fn assert_unclipped(&self) {
        let pager_width = self
            .pager
            .as_ref()
            .map_or(0, |pager| pager.width(self.spacing.gap) + self.spacing.gap);
        assert!(
            self.reading.width + self.forced.width + self.spacing.gap + pager_width
                <= self.width - 2 * (self.margin + self.spacing.padding)
        );
        for item in &self.items {
            assert!(item.width(self.spacing) <= item.cell.right - item.cell.left);
        }
    }

    pub fn paint(
        &self,
        dc: HDC,
        gdiplus: &GdiPlus,
        palette: Palette,
        hovered: Option<usize>,
        matte: Option<COLORREF>,
    ) -> Result<()> {
        boundary("candidate-paint", || {
            if dc.0.is_null() {
                return Err(E_FAIL.into());
            }
            let area = RECT {
                right: self.width,
                bottom: self.height,
                ..Default::default()
            };
            let brush = HBRUSH(unsafe { GetStockObject(DC_BRUSH) }.0);
            unsafe {
                SetBkMode(dc, TRANSPARENT);
                SetDCBrushColor(dc, matte.unwrap_or(palette.background));
                FillRect(dc, &area, brush);
            }
            {
                let shapes = gdiplus.graphics(dc)?;
                if matte.is_some() {
                    let diameter = self.corner_diameter();
                    shapes.rounded_rect(area, palette.border, diameter)?;
                    shapes.rounded_rect(
                        RECT {
                            left: 1,
                            top: 1,
                            right: area.right - 1,
                            bottom: area.bottom - 1,
                        },
                        palette.background,
                        (diameter - 2).max(1),
                    )?;
                }
                if let Some(pager) = &self.pager {
                    pager.arrows(&shapes, self.header(), self.spacing.gap, palette)?;
                }
                for (index, item) in self.items.iter().enumerate() {
                    if self.is_accented(index) || Some(index) == hovered {
                        let color = if self.is_accented(index) {
                            palette.accent
                        } else {
                            palette.hover
                        };
                        shapes.rounded_rect(item.cell, color, self.fonts.px(10))?;
                    }
                }
            }
            if let Some(hint) = &self.hint {
                unsafe { SetTextColor(dc, palette.text) };
                hint.draw(dc, &self.fonts.chinese, area, DT_CENTER | DT_END_ELLIPSIS);
                return Ok(());
            }
            self.paint_header(dc, palette);
            if let Some(status) = &self.status {
                let mut area = self.header();
                area.top += self.fonts.small_line;
                area.bottom += self.fonts.small_line;
                unsafe { SetTextColor(dc, palette.muted) };
                status.draw(dc, &self.fonts.small_chinese, area, DT_END_ELLIPSIS);
            }
            for (index, item) in self.items.iter().enumerate() {
                let (text, muted) = if self.is_accented(index) {
                    (palette.accent_text, palette.accent_muted)
                } else if Some(index) == hovered {
                    if palette.high_contrast {
                        unsafe {
                            SetDCBrushColor(dc, palette.hover_text);
                            FrameRect(dc, &item.cell, brush);
                        }
                    }
                    (
                        palette.hover_text,
                        if palette.high_contrast {
                            palette.hover_text
                        } else {
                            palette.muted
                        },
                    )
                } else {
                    (palette.text, palette.muted)
                };
                let note_color = if self.is_accented(index) {
                    palette.accent_note
                } else {
                    muted
                };
                self.paint_item(dc, item, text, muted, note_color);
            }
            Ok(())
        })
    }

    fn is_accented(&self, index: usize) -> bool {
        index == 0 && !self.predicting
    }

    fn header(&self) -> RECT {
        let left = self.margin + self.spacing.padding;
        RECT {
            left,
            top: self.margin,
            right: self.width - left,
            bottom: self.margin + self.fonts.small_line,
        }
    }

    fn header_before_pager(&self) -> RECT {
        let mut header = self.header();
        if let Some(pager) = &self.pager {
            header.right -= pager.width(self.spacing.gap) + self.spacing.gap;
        }
        header
    }

    fn reading_area(&self) -> RECT {
        let mut area = self.header_before_pager();
        if self.forced.width > 0 {
            area.right -= self.forced.width + self.spacing.gap;
        }
        area
    }

    fn paint_header(&self, dc: HDC, palette: Palette) {
        if let Some(pager) = &self.pager {
            unsafe { SetTextColor(dc, palette.text) };
            pager.number.draw(
                dc,
                &self.fonts.small_latin,
                pager.areas(self.header(), self.spacing.gap)[1],
                DT_RIGHT | DT_END_ELLIPSIS,
            );
        }
        unsafe { SetTextColor(dc, palette.muted) };
        if self.forced.width > 0 {
            let mut area = self.header_before_pager();
            area.left = (area.right - self.forced.width).max(area.left);
            self.forced.draw(
                dc,
                &self.fonts.small_chinese,
                area,
                DT_RIGHT | DT_END_ELLIPSIS,
            );
        }
        let flags = if self.predicting {
            DT_END_ELLIPSIS
        } else {
            Default::default()
        };
        self.reading
            .draw(dc, &self.fonts.small_latin, self.reading_area(), flags);
    }

    fn paint_item(&self, dc: HDC, item: &Item, text: COLORREF, number: COLORREF, note: COLORREF) {
        let (main_area, note_area) = self.rows.areas(item.cell);
        let right = item.cell.right - self.spacing.padding;
        let number_left = item.cell.left + self.spacing.padding;
        let number_right = (number_left + item.number.width).min(right);
        unsafe { SetTextColor(dc, number) };
        item.number.draw(
            dc,
            &self.fonts.small_latin,
            RECT {
                left: number_left,
                right: number_right,
                ..main_area
            },
            DT_END_ELLIPSIS,
        );
        let left = number_right + self.spacing.gap;
        unsafe { SetTextColor(dc, text) };
        item.text.draw(
            dc,
            self.fonts.candidate(item.language),
            RECT {
                left,
                right,
                ..main_area
            },
            DT_END_ELLIPSIS,
        );
        if self.rows.show_notes && !item.note.text.is_empty() {
            unsafe { SetTextColor(dc, note) };
            item.note.draw(
                dc,
                self.fonts.note(item.kana),
                RECT {
                    left,
                    right,
                    ..note_area
                },
                DT_END_ELLIPSIS,
            );
        }
    }
}

fn fit_widths(widths: &mut [i32], available: i32) {
    let total: i32 = widths.iter().sum();
    if total <= available {
        return;
    }
    // Cap the longest cells first so short candidates keep their full width.
    let (mut low, mut high) = (0, available);
    while low < high {
        let cap = low + (high - low + 1) / 2;
        if widths.iter().map(|&width| width.min(cap)).sum::<i32>() <= available {
            low = cap;
        } else {
            high = cap - 1;
        }
    }
    let mut spare = available - widths.iter().map(|&width| width.min(low)).sum::<i32>();
    for width in widths {
        if *width > low {
            *width = low + i32::from(spare > 0);
            spare = (spare - 1).max(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_width_uses_the_wider_text_line() {
        let spacing = Spacing {
            padding: 9,
            gap: 6,
            gutter: 2,
        };
        assert_eq!(spacing.cell_width(8, 40, 0), 72);
        assert_eq!(spacing.cell_width(8, 40, 15), 72);
        assert_eq!(spacing.cell_width(8, 40, 70), 102);
    }

    #[test]
    fn composition_note_fonts_scale_to_sixty_percent_with_a_dpi_floor() {
        for (dpi, base, expected) in [(96, 12, [10, 11, 13, 14]), (144, 18, [15, 16, 19, 22])] {
            for ((size, _), expected) in CandidateSize::CHOICES.into_iter().zip(expected) {
                let candidate = size.font_height(-base);
                assert_eq!(note_font_height(candidate, dpi, false), -expected);
            }
        }
        assert_eq!(note_font_height(8, 96, false), 10);
        assert_eq!(note_font_height(-18, 96, true), -13);
        assert_eq!(note_font_height(-12, 96, true), -11);
    }

    #[test]
    fn mixed_notes_use_one_shared_row_without_moving_the_header() {
        use fusion_core::CandidateSource;

        let dc = super::super::screenshots::MemoryDc::new();
        let fonts = Rc::new(Fonts::new(dc.0, 96, CandidateSize::Medium));
        let candidates = [
            Candidate {
                text: "憂受".into(),
                reading: "うじゅ".into(),
                language: Language::Japanese,
                source: CandidateSource::Dictionary,
                score: 0.0,
                annotation: None,
                covered_keys: 3,
                alternate_origins: Vec::new(),
            },
            Candidate {
                text: "ウジュー".into(),
                reading: "うじゅう".into(),
                language: Language::Japanese,
                source: CandidateSource::Loanword,
                score: 0.0,
                annotation: Some("〔德〕Arbeit".into()),
                covered_keys: 3,
                alternate_origins: Vec::new(),
            },
            Candidate {
                text: "山".into(),
                reading: "shan".into(),
                language: Language::Chinese,
                source: CandidateSource::Dictionary,
                score: 0.0,
                annotation: None,
                covered_keys: 2,
                alternate_origins: Vec::new(),
            },
        ];
        let content = Content {
            reading: "uju",
            composition_full: false,
            forced: None,
            candidates: &candidates,
            page: Page {
                has_next: true,
                ..Page::default()
            },
            japanese: true,
            note_engine: None,
        };
        let build = |candidates, japanese, history| {
            Layout::new(
                dc.0,
                fonts.clone(),
                1300,
                history,
                Content {
                    candidates,
                    japanese,
                    ..content
                },
                1,
            )
        };
        let mixed = build(&candidates, true, LayoutHistory::default());
        let only_notes = build(&candidates[..2], true, LayoutHistory::default());
        let reserved = build(&candidates[2..], true, LayoutHistory::default());
        let only_chinese = build(&candidates[2..], false, mixed.history());
        assert!(mixed.has_note_row() && only_notes.has_note_row() && reserved.has_note_row());
        assert_eq!(mixed.height, only_notes.height);
        assert_eq!(mixed.height, reserved.height);
        assert!(!only_chinese.has_note_row());
        assert_eq!(mixed.header(), only_chinese.header());
        assert_eq!(
            mixed.height - only_chinese.height,
            fonts.note_line + fonts.note_gap()
        );
        for (index, (item, note)) in mixed
            .items
            .iter()
            .zip(["うじゅ", "〔德〕Arbeit", ""])
            .enumerate()
        {
            assert_eq!(String::from_utf16(&item.note.text).unwrap(), note);
            let (main, secondary) = mixed.rows.areas(item.cell);
            assert_eq!(main.bottom + fonts.note_gap(), secondary.top);
            let point = LPARAM(((secondary.top as isize) << 16) | (item.cell.left as isize));
            assert_eq!(mixed.hit(point), Some(index));
        }
        mixed.assert_unclipped();
    }

    #[test]
    fn after_commit_predictions_keep_the_t55_note_rule() {
        use fusion_core::CandidateSource::AfterCommitPrediction;

        let dc = super::super::screenshots::MemoryDc::new();
        let fonts = Rc::new(Fonts::for_popup(dc.0, 96, CandidateSize::Medium, true));
        let annotated = Candidate {
            text: "日本".into(),
            reading: "にほん".into(),
            language: Language::Japanese,
            source: AfterCommitPrediction,
            score: 0.0,
            annotation: None,
            covered_keys: 0,
            alternate_origins: Vec::new(),
        };
        let plain = Candidate {
            text: "你好".into(),
            language: Language::Chinese,
            ..annotated.clone()
        };
        let page = |candidate: &Candidate, history| {
            Layout::new(
                dc.0,
                fonts.clone(),
                1300,
                history,
                Content {
                    reading: "联想",
                    composition_full: false,
                    forced: None,
                    candidates: std::slice::from_ref(candidate),
                    page: Page::default(),
                    japanese: true,
                    note_engine: None,
                },
                1,
            )
        };
        let one = page(&plain, LayoutHistory::default());
        let two = page(&annotated, one.history());
        let retained = page(&plain, two.history());
        assert!(!one.has_note_row());
        assert!(two.has_note_row() && retained.has_note_row());
        assert_eq!(two.height - one.height, fonts.note_line + fonts.px(1));
        assert_eq!(retained.height, two.height);
        assert!(!two.is_accented(0));
    }

    #[test]
    fn popup_places_shape_codes_in_the_small_note_run() {
        let pack = fusion_cli::DictionaryPack::fixtures().unwrap();
        let mut settings = fusion_core::Settings::default();
        settings.languages.japanese = false;
        settings.pinyin.auxiliary.enabled = true;
        settings.pinyin.auxiliary.show_shape_codes = true;
        let mut engine = Engine::new(settings);
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        for key in "yao[j".chars() {
            state.apply(crate::state::Key::Character(key), &mut engine, "");
        }
        let dc = unsafe { CreateCompatibleDC(None) };
        assert!(!dc.is_invalid());
        let mut content = Content::from(&state);
        content.japanese = false;
        content.note_engine = Some(&engine);
        let layout = Layout::new(
            dc,
            Rc::new(Fonts::new(dc, 96, CandidateSize::Medium)),
            2000,
            LayoutHistory::default(),
            content,
            1,
        );
        let first = &layout.items[0];
        let candidate = String::from_utf16(&first.text.text).unwrap();
        let note = String::from_utf16(&first.note.text).unwrap();
        let kana = first.kana;
        assert!(layout.rows.show_notes);
        drop(layout);
        let _ = unsafe { DeleteDC(dc) };
        assert_eq!(
            (candidate.as_str(), note.as_str(), kana),
            ("钥", "j", false)
        );
    }

    #[test]
    fn icu_reports_grapheme_boundaries_in_utf16() {
        let text: Vec<_> = "中Ab😀か\u{3099}👩‍💻語".encode_utf16().collect();
        assert_eq!(grapheme_breaks(&text), [1, 2, 3, 5, 7, 12]);
    }

    #[test]
    fn width_limit_keeps_short_items_and_splits_the_rest() {
        let mut widths = [290, 60, 160, 55];
        fit_widths(&mut widths, 300);
        assert_eq!(widths, [93, 60, 92, 55]);
        fit_widths(&mut widths, 2);
        assert_eq!(widths, [1, 1, 0, 0]);
    }
}
