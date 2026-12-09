use std::path::Path;
use std::ptr;

use fusion_cli::DictionaryPack;
use fusion_core::{Candidate, CandidateSource, Engine, InputMode, Language, Settings};
use windows::Win32::Foundation::{COLORREF, GENERIC_WRITE, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::core::HSTRING;

use super::geometry::{Placement, stable_width};
use super::paint::{Content, Fonts, Layout, LayoutHistory};
use super::shapes::GdiPlus;
use super::theme::{Palette, system_accent};
use super::{DpiContext, Rc};
use crate::settings::CandidateSize;
use crate::state::{Change, Key, State};
use fusion_session::Page;

pub(in crate::win) struct MemoryDc(pub HDC);

impl MemoryDc {
    pub fn new() -> Self {
        let dc = unsafe { CreateCompatibleDC(None) };
        assert!(!dc.0.is_null());
        Self(dc)
    }
}

impl Drop for MemoryDc {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.0);
        }
    }
}

pub(in crate::win) struct Bitmap<'a> {
    dc: &'a MemoryDc,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    stride: u32,
    height: u32,
}

impl<'a> Bitmap<'a> {
    pub fn new(dc: &'a MemoryDc, width: i32, height: i32) -> Self {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // Top down, matching the PNG row order.
                biPlanes: 1,
                biBitCount: 24,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = ptr::null_mut();
        let bitmap =
            unsafe { CreateDIBSection(Some(dc.0), &info, DIB_RGB_COLORS, &mut bits, None, 0) }
                .unwrap();
        assert!(!bits.is_null());
        let previous = unsafe { SelectObject(dc.0, HGDIOBJ(bitmap.0)) };
        assert!(!previous.0.is_null());
        Self {
            dc,
            bitmap,
            previous,
            bits: bits.cast(),
            stride: (3 * width as u32).next_multiple_of(4),
            height: height as u32,
        }
    }

    pub fn pixels(&self) -> &[u8] {
        unsafe {
            assert!(GdiFlush().as_bool());
            std::slice::from_raw_parts(self.bits, (self.stride * self.height) as usize)
        }
    }
}

impl Drop for Bitmap<'_> {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc.0, self.previous);
            let _ = DeleteObject(HGDIOBJ(self.bitmap.0));
        }
    }
}

pub(in crate::win) fn save_png(
    factory: &IWICImagingFactory,
    path: &Path,
    width: u32,
    dpi: u32,
    bitmap: &Bitmap<'_>,
) {
    unsafe {
        let stream = factory.CreateStream().unwrap();
        stream
            .InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)
            .unwrap();
        let encoder = factory
            .CreateEncoder(&GUID_ContainerFormatPng, ptr::null())
            .unwrap();
        encoder
            .Initialize(&stream, WICBitmapEncoderNoCache)
            .unwrap();
        let mut frame = None;
        let mut options = None;
        encoder.CreateNewFrame(&mut frame, &mut options).unwrap();
        let frame = frame.unwrap();
        frame.Initialize(options.as_ref()).unwrap();
        frame.SetSize(width, bitmap.height).unwrap();
        frame.SetResolution(f64::from(dpi), f64::from(dpi)).unwrap();
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format).unwrap();
        assert_eq!(format, GUID_WICPixelFormat24bppBGR);
        frame
            .WritePixels(bitmap.height, bitmap.stride, bitmap.pixels())
            .unwrap();
        frame.Commit().unwrap();
        encoder.Commit().unwrap();
    }
}

pub(in crate::win) struct Com;

impl Com {
    pub fn initialize() -> Self {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() }.unwrap();
        Self
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

#[test]
#[ignore = "writes the review image to FUSION_IME_HOME/screenshots/t23"]
fn render_incognito_indicator_screenshot() {
    use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx};

    let root = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1 first");
    let output = Path::new(&root).join("screenshots/t23");
    std::fs::create_dir_all(&output).unwrap();
    let _com = Com::initialize();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let dc = MemoryDc::new();
    let bitmap = Bitmap::new(&dc, 184, 88);
    unsafe {
        PatBlt(dc.0, 0, 0, 184, 88, WHITENESS).unwrap();
        for (left, incognito) in [(12, false), (108, true)] {
            let icon = crate::win::langbar::mode_icon(None, true, incognito, false, false).unwrap();
            let drawn = DrawIconEx(dc.0, left, 12, icon, 64, 64, 0, None, DI_NORMAL);
            DestroyIcon(icon).unwrap();
            drawn.unwrap();
        }
    }
    let pixels = bitmap.pixels();
    let pixel = |x: usize, y: usize| &pixels[y * bitmap.stride as usize + x * 3..][..3];
    assert_eq!(pixel(69, 14), [0xff; 3]);
    assert_eq!(pixel(165, 14), [0xc0, 0x52, 0x30]);
    assert_eq!(pixel(69, 72), pixel(165, 72));
    save_png(
        &factory,
        &output.join("incognito-indicator.png"),
        184,
        96,
        &bitmap,
    );
}

#[test]
#[ignore = "writes offscreen review images to FUSION_IME_HOME/screenshots/t25"]
fn render_memory_status_screenshots() {
    use crate::menu::{Action, Item, Menu};
    use crate::win::{
        langbar::mode_icon,
        memory_status::{export_summary, import_summary, issue_text},
    };
    use fusion_core::ranking::{MemoryErrorCode, MemoryImportReport, MemoryIssue};
    use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx};

    let root = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1 first");
    let output = Path::new(&root).join("screenshots/t25");
    std::fs::create_dir_all(&output).unwrap();
    let _com = Com::initialize();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let config = crate::settings::Config::default();
    let menu = Menu::new(&config, Some(MemoryErrorCode::LockTimeout), false);
    let warning = menu
        .items
        .iter()
        .find_map(|item| match item {
            Item::Status(text) => Some(text),
            _ => None,
        })
        .unwrap();
    let retry = menu
        .items
        .iter()
        .find_map(|item| match item {
            Item::Command { id, text, .. } if menu.action(*id) == Some(Action::RetryMemory) => {
                Some(*text)
            }
            _ => None,
        })
        .unwrap();
    let dc = MemoryDc::new();
    let font = unsafe {
        let mut spec = LOGFONTW {
            lfHeight: -17,
            ..Default::default()
        };
        for (slot, unit) in spec
            .lfFaceName
            .iter_mut()
            .zip("Microsoft YaHei UI".encode_utf16())
        {
            *slot = unit;
        }
        CreateFontIndirectW(&spec)
    };
    let draw_text = |x, y, text: &str| {
        let mut area = RECT {
            left: x,
            top: y,
            right: 560,
            bottom: y + 76,
        };
        let mut units: Vec<_> = text.encode_utf16().collect();
        unsafe {
            let previous = SelectObject(dc.0, HGDIOBJ(font.0));
            SetBkMode(dc.0, TRANSPARENT);
            assert!(DrawTextW(dc.0, &mut units, &mut area, DT_NOPREFIX) > 0);
            SelectObject(dc.0, previous);
        }
    };
    {
        let bitmap = Bitmap::new(&dc, 568, 174);
        unsafe {
            PatBlt(dc.0, 0, 0, 568, 174, WHITENESS).unwrap();
            for (left, failed) in [(16, true), (344, false)] {
                let icon = mode_icon(None, false, false, failed, false).unwrap();
                let drawn = DrawIconEx(dc.0, left, 48, icon, 64, 64, 0, None, DI_NORMAL);
                DestroyIcon(icon).unwrap();
                drawn.unwrap();
            }
        }
        draw_text(16, 10, "存盘失败");
        draw_text(344, 10, "恢复后");
        draw_text(16, 117, warning);
        draw_text(16, 143, retry);
        draw_text(344, 117, "导入词库…\n导出词库…");
        let pixels = bitmap.pixels();
        let pixel = |x: usize, y: usize| &pixels[y * bitmap.stride as usize + x * 3..][..3];
        assert_eq!(pixel(18, 86), [0x15, 0x35, 0xbe]);
        assert_eq!(pixel(346, 86), [0xff; 3]);
        save_png(
            &factory,
            &output.join("language-bar-and-menu.png"),
            568,
            96,
            &bitmap,
        );
    }
    {
        let bitmap = Bitmap::new(&dc, 568, 168);
        unsafe {
            PatBlt(dc.0, 0, 0, 568, 168, WHITENESS).unwrap();
        }
        let issue = MemoryIssue {
            code: MemoryErrorCode::InvalidRow,
            message: MemoryErrorCode::InvalidRow.message(),
            line: 4,
        };
        draw_text(
            16,
            11,
            &import_summary(MemoryImportReport {
                added: 2,
                merged: 1,
                skipped: 1,
                first_issue: Some(issue),
                error: None,
            }),
        );
        draw_text(16, 93, &export_summary(3));
        draw_text(
            16,
            131,
            &format!(
                "导入失败。{}。",
                issue_text(MemoryIssue {
                    code: MemoryErrorCode::NotFound,
                    message: MemoryErrorCode::NotFound.message(),
                    line: 0
                })
            ),
        );
        save_png(
            &factory,
            &output.join("import-and-export-notices.png"),
            568,
            96,
            &bitmap,
        );
    }
    unsafe {
        assert!(DeleteObject(HGDIOBJ(font.0)).as_bool());
    }
}

#[test]
#[ignore = "writes the review images to FUSION_IME_HOME/screenshots/t14"]
fn render_candidate_screenshots() {
    let root = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1 first");
    let root = Path::new(&root);
    let output = root.join("screenshots").join("t14");
    std::fs::create_dir_all(&output).unwrap();
    let pack = DictionaryPack::load(&root.join("dict")).expect("full dictionaries");
    let _dpi = DpiContext::enter();
    let _com = Com::initialize();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let dc = MemoryDc::new();
    let gdiplus = GdiPlus::new().unwrap();
    let accent = system_accent();
    for (name, keys, shuangpin, tab) in [
        ("rshe-xiaohe", "rshe", true, false),
        ("taberu", "taberu", false, false),
        ("nakano", "nakano", false, false),
        ("tsunami", "tsunami", false, false),
        ("computer", "computer", false, false),
        ("tab-japanese", "made", false, true),
    ] {
        let mut settings = Settings::default();
        if shuangpin {
            settings.input_mode = InputMode::Shuangpin {
                scheme_id: "xiaohe".into(),
            };
        }
        let mut engine = Engine::new(settings);
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        for c in keys.chars() {
            state.apply(Key::Character(c), &mut engine, "");
        }
        if tab {
            state.apply(Key::Tab, &mut engine, "");
            assert_eq!(state.forced_language(), Some(Language::Japanese));
        }
        assert!(!state.candidates().is_empty());
        if shuangpin {
            assert_eq!(state.reading, "rong he");
        }
        for (dpi, percent) in [(96, 100), (144, 150)] {
            let fonts = Rc::new(Fonts::new(dc.0, dpi, CandidateSize::Small));
            let layout = Layout::new(
                dc.0,
                fonts,
                2200,
                LayoutHistory::default(),
                Content::from(&state),
                0,
            );
            assert_eq!(layout.hit(LPARAM(0)), None);
            let bitmap = Bitmap::new(&dc, layout.width, layout.height);
            for (dark, theme) in [(false, "light"), (true, "dark")] {
                layout
                    .paint(dc.0, &gdiplus, Palette::standard(dark, accent), None, None)
                    .unwrap();
                let path = output.join(format!("{name}-{theme}-{percent}.png"));
                save_png(&factory, &path, layout.width as u32, dpi, &bitmap);
                println!("{}", path.display());
            }
        }
    }
}

#[test]
#[ignore = "writes the review images to FUSION_IME_HOME/screenshots/t21"]
fn render_after_commit_prediction_screenshots() {
    let root = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1 first");
    let root = Path::new(&root);
    let output = root.join("screenshots").join("t21");
    std::fs::create_dir_all(&output).unwrap();
    let pack = DictionaryPack::load(&root.join("dict")).expect("full dictionaries");
    let mut settings = Settings::default();
    settings.prediction.after_commit = true;
    let mut engine = Engine::new(settings);
    engine.attach_dictionaries(pack.views());
    let mut state = State::default();
    for key in "women".chars() {
        state.apply(Key::Character(key), &mut engine, "");
    }
    let index = state
        .candidates()
        .iter()
        .position(|c| c.text == "我们")
        .unwrap();
    assert!(matches!(
        state.apply(Key::Select(index), &mut engine, ""),
        Change::Commit { .. }
    ));
    assert!(state.is_predicting() && state.preedit.is_empty());
    let content = Content::from(&state);
    assert_eq!(content.reading, "联想");
    assert!(content.candidates.iter().any(|c| c.text == "的"));
    assert_eq!(content.page, Page::default());

    let _dpi = DpiContext::enter();
    let _com = Com::initialize();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let dc = MemoryDc::new();
    let gdiplus = GdiPlus::new().unwrap();
    let dpi = 96;
    let fonts = Rc::new(Fonts::for_popup(dc.0, dpi, CandidateSize::Medium, true));
    let layout = Layout::new(dc.0, fonts, 1200, LayoutHistory::default(), content, 0);
    layout.assert_unclipped();
    let bitmap = Bitmap::new(&dc, layout.width, layout.height);
    for (dark, file) in [
        (false, "prediction-light.png"),
        (true, "prediction-dark.png"),
    ] {
        layout
            .paint(
                dc.0,
                &gdiplus,
                Palette::standard(dark, system_accent()),
                None,
                None,
            )
            .unwrap();
        let path = output.join(file);
        save_png(&factory, &path, layout.width as u32, dpi, &bitmap);
        println!("{}", path.display());
    }
}

#[test]
fn candidate_window_shows_and_clears_composition_limit() {
    let mut engine = Engine::new(Settings::default());
    let mut state = State::default();
    let dc = MemoryDc::new();
    let fonts = Rc::new(Fonts::new(dc.0, 96, CandidateSize::Medium));
    let layout = |state: &State| {
        Layout::new(
            dc.0,
            fonts.clone(),
            1000,
            LayoutHistory::default(),
            Content::from(state),
            0,
        )
    };
    for _ in 0..fusion_session::MAX_KEYS - 1 {
        state.apply(Key::Character('a'), &mut engine, "");
    }
    let normal_height = layout(&state).height;
    state.apply(Key::Character('a'), &mut engine, "");
    assert!(Content::from(&state).composition_full);
    assert!(layout(&state).height > normal_height);
    state.apply(Key::Backspace, &mut engine, "");
    assert!(!Content::from(&state).composition_full);
    assert_eq!(layout(&state).height, normal_height);
    state.apply(Key::Character('a'), &mut engine, "");
    assert!(matches!(
        state.apply(Key::Select(0), &mut engine, ""),
        Change::Commit { .. }
    ));
    assert!(!Content::from(&state).composition_full);
}

#[test]
#[ignore = "writes the review image to FUSION_IME_HOME/screenshots/t35"]
fn render_composition_full_screenshot() {
    let root = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1 first");
    let output = Path::new(&root).join("screenshots/t35");
    std::fs::create_dir_all(&output).unwrap();
    let pack = DictionaryPack::fixtures().unwrap();
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(pack.views());
    let mut state = State::default();
    for key in "zhongguo".chars().cycle().take(fusion_session::MAX_KEYS) {
        state.apply(Key::Character(key), &mut engine, "");
    }
    assert!(Content::from(&state).composition_full);
    assert!(!state.candidates().is_empty());
    let _dpi = DpiContext::enter();
    let _com = Com::initialize();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let dc = MemoryDc::new();
    let gdiplus = GdiPlus::new().unwrap();
    let fonts = Rc::new(Fonts::new(dc.0, 96, CandidateSize::Medium));
    let layout = Layout::new(
        dc.0,
        fonts,
        900,
        LayoutHistory::default(),
        Content::from(&state),
        0,
    );
    let bitmap = Bitmap::new(&dc, layout.width, layout.height);
    layout
        .paint(
            dc.0,
            &gdiplus,
            Palette::standard(false, system_accent()),
            None,
            None,
        )
        .unwrap();
    save_png(
        &factory,
        &output.join("windows.png"),
        layout.width as u32,
        96,
        &bitmap,
    );
}

#[test]
#[ignore = "writes the review images to FUSION_IME_HOME/screenshots/t36"]
fn render_reading_head_ellipsis_screenshots() {
    let root = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1 first");
    let output = Path::new(&root).join("screenshots/t36");
    std::fs::create_dir_all(&output).unwrap();
    let pack = DictionaryPack::fixtures().unwrap();
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(pack.views());
    let mut state = State::default();

    let _dpi = DpiContext::enter();
    let _com = Com::initialize();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let dc = MemoryDc::new();
    let gdiplus = GdiPlus::new().unwrap();
    let dpi = 96;
    let fonts = Rc::new(Fonts::new(dc.0, dpi, CandidateSize::Medium));
    let palette = Palette::standard(false, system_accent());

    let mut keys = "zhongguo".chars().cycle();
    for (count, full, file) in [
        (120, false, "reading.png"),
        (fusion_session::MAX_KEYS - 120, true, "reading-at-limit.png"),
    ] {
        for key in keys.by_ref().take(count) {
            state.apply(Key::Character(key), &mut engine, "");
        }
        let content = Content::from(&state);
        assert_eq!(content.composition_full, full);
        assert!(!content.candidates.is_empty());
        let layout = Layout::new(
            dc.0,
            fonts.clone(),
            908,
            LayoutHistory::default(),
            content,
            0,
        );
        let reading = layout.displayed_reading();
        let suffix = reading
            .strip_prefix('…')
            .expect("reading begins with an ellipsis");
        assert!(content.reading.ends_with(suffix));
        assert!(suffix.ends_with("zhong guo zhong guo"), "{reading}");

        let bitmap = Bitmap::new(&dc, layout.width, layout.height);
        layout.paint(dc.0, &gdiplus, palette, None, None).unwrap();
        let path = output.join(file);
        save_png(&factory, &path, layout.width as u32, dpi, &bitmap);
        println!("{}: {reading}", path.display());
    }
}

#[test]
#[ignore = "writes the review images to FUSION_IME_HOME/screenshots/t17a"]
fn render_candidate_size_screenshots() {
    let root = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1 first");
    let output = Path::new(&root).join("screenshots").join("t17a");
    std::fs::create_dir_all(&output).unwrap();
    let _dpi = DpiContext::enter();
    let _com = Com::initialize();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let dc = MemoryDc::new();
    let gdiplus = GdiPlus::new().unwrap();
    let accent = system_accent();
    let candidate = |text: &str, reading: &str, language| Candidate {
        text: text.into(),
        reading: reading.into(),
        language,
        source: CandidateSource::Dictionary,
        score: 0.0,
        annotation: None,
        alternate_origins: Vec::new(),
        covered_keys: reading.len(),
    };
    let candidates = [
        candidate("中野", "なかの", Language::Japanese),
        candidate(
            "東京都交響楽団",
            "とうきょうとこうきょうがくだん",
            Language::Japanese,
        ),
        candidate("中华人民共和国国歌演奏会", "", Language::Chinese),
        candidate("orchestra", "", Language::English),
    ];
    for (dpi, percent) in [(96, 100), (144, 150)] {
        let mut previous_height = 0;
        for (size, name) in [
            (CandidateSize::Small, "small"),
            (CandidateSize::Medium, "medium"),
            (CandidateSize::Large, "large"),
            (CandidateSize::ExtraLarge, "extra-large"),
        ] {
            let layout = Layout::new(
                dc.0,
                Rc::new(Fonts::new(dc.0, dpi, size)),
                2200,
                LayoutHistory::default(),
                Content {
                    reading: "toukyoutokoukyougakudan",
                    composition_full: false,
                    forced: Some(Language::Japanese),
                    candidates: &candidates,
                    page: Page::default(),
                    japanese: true,
                    note_engine: None,
                },
                0,
            );
            layout.assert_unclipped();
            assert!(layout.height > previous_height);
            previous_height = layout.height;
            let bitmap = Bitmap::new(&dc, layout.width, layout.height);
            for (dark, theme) in [(false, "light"), (true, "dark")] {
                layout
                    .paint(dc.0, &gdiplus, Palette::standard(dark, accent), None, None)
                    .unwrap();
                let path = output.join(format!("{name}-{theme}-{percent}.png"));
                save_png(&factory, &path, layout.width as u32, dpi, &bitmap);
                println!("{}", path.display());
            }
        }
    }
}

#[test]
#[ignore = "writes the review images to FUSION_IME_HOME/screenshots/t17b"]
fn render_candidate_paging_screenshots() {
    let root = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1 first");
    let root = Path::new(&root);
    let output = root.join("screenshots").join("t17b");
    std::fs::create_dir_all(&output).unwrap();
    let fixtures = DictionaryPack::fixtures().unwrap();
    let mut settings = Settings::default();
    settings.languages.english = false;
    let mut chinese = Engine::new(settings);
    chinese.attach_dictionaries(fixtures.views());
    let mut state = State::default();
    for c in "shi".chars() {
        state.apply(Key::Character(c), &mut chinese, "");
    }
    state.apply(Key::Tab, &mut chinese, "");
    state.apply(Key::Tab, &mut chinese, "");
    assert_eq!(state.forced_language(), Some(Language::Chinese));
    assert_eq!(
        state.page(),
        Page {
            index: 0,
            has_previous: false,
            has_next: true
        }
    );
    let first = state.clone();
    assert!(matches!(
        state.apply(Key::NextPage, &mut chinese, ""),
        Change::Candidates
    ));
    assert_eq!(
        state.page(),
        Page {
            index: 1,
            has_previous: true,
            has_next: true
        }
    );
    let middle = state.clone();
    while state.page().has_next {
        assert!(matches!(
            state.apply(Key::NextPage, &mut chinese, ""),
            Change::Candidates
        ));
    }
    let last = state;

    let mut single = State::default();
    for c in "made".chars() {
        single.apply(Key::Character(c), &mut chinese, "");
    }
    single.apply(Key::Tab, &mut chinese, "");
    if single.forced_language() == Some(Language::Chinese) {
        single.apply(Key::Tab, &mut chinese, "");
    }
    assert_eq!(single.forced_language(), Some(Language::Japanese));
    assert_eq!(single.page(), Page::default());

    let _dpi = DpiContext::enter();
    let _com = Com::initialize();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let dc = MemoryDc::new();
    let gdiplus = GdiPlus::new().unwrap();
    let dpi = 96;
    let fonts = Rc::new(Fonts::new(dc.0, dpi, CandidateSize::Medium));
    let accent = system_accent();
    for (name, state) in [
        ("first", first),
        ("middle", middle),
        ("last", last),
        ("single", single),
    ] {
        assert!(!state.candidates().is_empty());
        let layout = Layout::new(
            dc.0,
            fonts.clone(),
            2200,
            LayoutHistory::default(),
            Content::from(&state),
            0,
        );
        layout.assert_unclipped();
        let bitmap = Bitmap::new(&dc, layout.width, layout.height);
        for (dark, theme) in [(false, "light"), (true, "dark")] {
            layout
                .paint(dc.0, &gdiplus, Palette::standard(dark, accent), None, None)
                .unwrap();
            let path = output.join(format!("{name}-{theme}.png"));
            save_png(&factory, &path, layout.width as u32, dpi, &bitmap);
            println!("{}", path.display());
        }
    }
}

#[test]
#[ignore = "writes the full-dictionary review images to FUSION_IME_HOME/screenshots/t17c"]
fn render_stable_candidate_screenshots() {
    let root = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1 first");
    let root = Path::new(&root);
    let output = root.join("screenshots").join("t17c");
    std::fs::create_dir_all(&output).unwrap();
    let pack = DictionaryPack::load(&root.join("dict")).unwrap();
    let mut engine = Engine::new(Settings::default());
    engine.attach_dictionaries(pack.views());

    let _dpi = DpiContext::enter();
    let _com = Com::initialize();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let dc = MemoryDc::new();
    let gdiplus = GdiPlus::new().unwrap();
    let fonts = Rc::new(Fonts::new(dc.0, 96, CandidateSize::Medium));
    let palette = Palette::standard(false, system_accent());
    let mut state = State::default();
    let mut previous: Option<Placement> = None;
    let work = RECT {
        right: 1300,
        bottom: 800,
        ..Default::default()
    };
    let anchor = RECT {
        left: 80,
        right: 80,
        top: 100,
        bottom: 120,
    };
    let mut history = LayoutHistory::default();
    for (index, c) in "nihaoshijie".chars().enumerate() {
        assert!(matches!(
            state.apply(Key::Character(c), &mut engine, ""),
            Change::Preedit
        ));
        let layout = Layout::new(
            dc.0,
            fonts.clone(),
            Placement::max_width(previous, work),
            history,
            Content::from(&state),
            0,
        );
        assert!(layout.width >= history.width);
        let next = Placement::place(
            previous,
            anchor,
            work,
            layout.width,
            layout.height,
            4,
            layout.width / 3,
        )
        .unwrap();
        assert_eq!(next.rect.left, anchor.left);
        assert_eq!(next.rect.top, anchor.bottom + 4);
        previous = Some(next);
        history = layout.history();
        let width = layout.width;
        let bitmap = Bitmap::new(&dc, width, layout.height);
        layout
            .paint(dc.0, &gdiplus, palette, None, Some(COLORREF(0xccc5bb)))
            .unwrap();
        let path = output.join(format!("{:02}-{}-light-100.png", index + 1, state.preedit));
        save_png(&factory, &path, width as u32, 96, &bitmap);
        println!("{}: {width}x{}", state.preedit, layout.height);
    }
}

#[test]
#[ignore = "writes the full-dictionary review images to FUSION_IME_HOME/screenshots/t54"]
fn render_candidate_shrink_screenshots() {
    let root = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1 first");
    let root = Path::new(&root);
    let output = root.join("screenshots/t54");
    std::fs::create_dir_all(&output).unwrap();
    let pack = DictionaryPack::load(&root.join("dict")).unwrap();
    let _dpi = DpiContext::enter();
    let _com = Com::initialize();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let dc = MemoryDc::new();
    let gdiplus = GdiPlus::new().unwrap();
    let fonts = Rc::new(Fonts::new(dc.0, 96, CandidateSize::Medium));
    let palette = Palette::standard(false, system_accent());
    let work = RECT {
        right: 1300,
        bottom: 800,
        ..Default::default()
    };
    let anchor = RECT {
        left: 80,
        right: 80,
        top: 100,
        bottom: 120,
    };

    for (keys, input_mode, screenshots) in [
        ("nihaoshijie", InputMode::FullPinyin, true),
        ("nihkuiji", xiaohe(), false),
        ("ujuz", xiaohe(), true),
    ] {
        let mut engine = Engine::new(Settings {
            input_mode,
            ..Settings::default()
        });
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        let mut previous: Option<Placement> = None;
        let mut history = LayoutHistory::default();
        for (index, c) in keys.chars().enumerate() {
            assert!(matches!(
                state.apply(Key::Character(c), &mut engine, ""),
                Change::Preedit
            ));
            let limit = Placement::max_width(previous, work);
            let content = Content::from(&state);
            let layout = Layout::new(dc.0, fonts.clone(), limit, history, content, 0);
            let needed = Layout::new(
                dc.0,
                fonts.clone(),
                limit,
                LayoutHistory::default(),
                content,
                0,
            )
            .width;
            let next = Placement::place(
                previous,
                anchor,
                work,
                layout.width,
                layout.height,
                CandidateSize::Medium.pixels(96, 3),
                layout.width / 3,
            )
            .unwrap();
            if screenshots {
                let bitmap = Bitmap::new(&dc, layout.width, layout.height);
                layout
                    .paint(dc.0, &gdiplus, palette, None, Some(COLORREF(0xccc5bb)))
                    .unwrap();
                let path = output.join(format!(
                    "{keys}-{:02}-{}-light-100.png",
                    index + 1,
                    state.preedit
                ));
                save_png(&factory, &path, layout.width as u32, 96, &bitmap);
            }
            println!(
                "{keys} {}: {needed} -> {}x{}",
                state.preedit, layout.width, layout.height
            );
            if state.preedit == "ujuz" {
                // Two-line cells may make `uju` too narrow to trigger a later shrink.
                assert!(needed < history.width);
                assert_eq!(layout.width, stable_width(needed, history.width, limit));
                assert_eq!(next.rect.left, previous.unwrap().rect.left);
                layout.assert_unclipped();
            } else {
                assert!(layout.width >= history.width);
            }
            previous = Some(next);
            history = layout.history();
        }
    }
}

#[test]
#[ignore = "writes the full-dictionary review images to FUSION_IME_HOME/screenshots/t55b"]
fn render_fixed_candidate_rows_screenshots() {
    let root = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1 first");
    let root = Path::new(&root);
    let output = root.join("screenshots/t55b");
    std::fs::create_dir_all(&output).unwrap();
    let pack = DictionaryPack::load(&root.join("dict")).unwrap();
    let _dpi = DpiContext::enter();
    let _com = Com::initialize();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let dc = MemoryDc::new();
    let gdiplus = GdiPlus::new().unwrap();
    let render = |layout: &Layout, dark, file: &str| {
        save_candidate_screenshot(layout, &dc, &gdiplus, &factory, dark, &output.join(file));
    };

    let mut engine = Engine::new(Settings {
        input_mode: xiaohe(),
        ..Settings::default()
    });
    engine.attach_dictionaries(pack.views());
    let mut uju = State::default();
    for c in "uju".chars() {
        uju.apply(Key::Character(c), &mut engine, "");
    }
    let content = Content::from(&uju);
    assert_eq!(content.candidates.len(), 9);
    let note_count = content
        .candidates
        .iter()
        .filter(|c| crate::candidate_display::candidate_note(c).is_some())
        .count();
    assert!(note_count > content.candidates.len() / 2);
    println!(
        "uju: {} candidates, {note_count} notes",
        content.candidates.len()
    );
    for (dpi, percent) in [(96, 100), (144, 150)] {
        let mut previous_height = 0;
        for (size, name) in [
            (CandidateSize::Small, "small"),
            (CandidateSize::Medium, "medium"),
            (CandidateSize::Large, "large"),
            (CandidateSize::ExtraLarge, "extra-large"),
        ] {
            let fonts = Rc::new(Fonts::new(dc.0, dpi, size));
            let (candidate_px, note_px) = fonts.font_heights();
            assert_eq!(
                note_px,
                ((candidate_px * 6 + 5) / 10).max(CandidateSize::Small.pixels(dpi, 10))
            );
            assert!(note_px < candidate_px);
            let max_width = 1300 * dpi as i32 / 96;
            let layout = Layout::new(dc.0, fonts, max_width, LayoutHistory::default(), content, 0);
            layout.assert_unclipped();
            assert!(layout.has_note_row());
            assert!(layout.height > previous_height);
            previous_height = layout.height;
            let plain = Layout::new(
                dc.0,
                layout.fonts.clone(),
                max_width,
                LayoutHistory::default(),
                Content {
                    candidates: &[],
                    japanese: false,
                    ..content
                },
                0,
            );
            println!(
                "uju {name} {percent}%: {}x{}, font {candidate_px}/{note_px} px, gap {} px, one row {} px",
                layout.width,
                layout.height,
                layout.fonts.note_gap(),
                plain.height
            );
            if dpi == 96 || size == CandidateSize::Medium {
                render(&layout, false, &format!("uju-{name}-light-{percent}.png"));
            }
            if dpi == 96 && size == CandidateSize::Medium {
                render(&layout, true, "uju-medium-dark-100.png");
            }
        }
    }

    let fonts = Rc::new(Fonts::new(dc.0, 96, CandidateSize::Medium));
    let mut settings = Settings::default();
    settings.languages.english = false;
    settings.languages.japanese = false;
    let mut chinese_engine = Engine::new(settings);
    chinese_engine.attach_dictionaries(pack.views());
    let mut chinese = State::default();
    for c in "shi".chars() {
        chinese.apply(Key::Character(c), &mut chinese_engine, "");
    }
    assert!(!chinese.candidates().is_empty());
    assert!(
        chinese
            .candidates()
            .iter()
            .all(|c| c.language == Language::Chinese)
    );
    let layout = Layout::new(
        dc.0,
        fonts.clone(),
        1300,
        LayoutHistory::default(),
        Content {
            japanese: false,
            ..Content::from(&chinese)
        },
        0,
    );
    assert!(!layout.has_note_row());
    render(&layout, false, "chinese-only-light-100.png");

    for (keys, input_mode) in [
        ("nihaoshijie", InputMode::FullPinyin),
        ("nihcuijp", xiaohe()),
    ] {
        let mut engine = Engine::new(Settings {
            input_mode,
            ..Settings::default()
        });
        engine.attach_dictionaries(pack.views());
        let mut state = State::default();
        let mut history = LayoutHistory::default();
        let mut first_height = None;
        for (index, c) in keys.chars().enumerate() {
            assert!(matches!(
                state.apply(Key::Character(c), &mut engine, ""),
                Change::Preedit
            ));
            let layout = Layout::new(dc.0, fonts.clone(), 1300, history, Content::from(&state), 0);
            let next = layout.history();
            assert!(next.width >= history.width, "{keys} {}", state.preedit);
            assert!(layout.has_note_row());
            assert_eq!(
                layout.height,
                *first_height.get_or_insert(layout.height),
                "{keys} {}",
                state.preedit
            );
            render(
                &layout,
                false,
                &format!("{keys}-{:02}-{}-light-100.png", index + 1, state.preedit),
            );
            println!(
                "{keys} {}: {}x{}",
                state.preedit, layout.width, layout.height
            );
            history = next;
        }
        assert_eq!(state.candidates()[0].text, "你好世界");
    }
}

#[test]
#[ignore = "writes the full-dictionary review images to FUSION_IME_HOME/screenshots/t59"]
fn render_mixed_kana_note_screenshots() {
    use crate::candidate_display::{Note, candidate_note};

    let root = std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1 first");
    let root = Path::new(&root);
    let output = root.join("screenshots/t59");
    let pack = DictionaryPack::load(&root.join("dict")).unwrap();
    let mut engine = Engine::new(Settings {
        input_mode: xiaohe(),
        ..Settings::default()
    });
    engine.attach_dictionaries(pack.views());
    let mut state = State::default();
    for c in "pcru".chars() {
        assert!(matches!(
            state.apply(Key::Character(c), &mut engine, ""),
            Change::Preedit
        ));
    }
    let content = Content::from(&state);
    assert_eq!(content.page.index, 0);
    for (text, reading) in [("抛る", "ほうる"), ("炮る", "あぶる")] {
        let candidate = content.candidates.iter().find(|c| c.text == text).unwrap();
        assert_eq!(candidate_note(candidate), Some(Note::Kana(reading)));
    }

    let _dpi = DpiContext::enter();
    let _com = Com::initialize();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let dc = MemoryDc::new();
    let gdiplus = GdiPlus::new().unwrap();
    let fonts = Rc::new(Fonts::new(dc.0, 96, CandidateSize::Medium));
    let layout = Layout::new(dc.0, fonts, 1300, LayoutHistory::default(), content, 0);
    layout.assert_unclipped();
    assert!(layout.has_note_row());
    std::fs::create_dir_all(&output).unwrap();
    for (dark, theme) in [(false, "light"), (true, "dark")] {
        let path = output.join(format!("pcru-{theme}.png"));
        save_candidate_screenshot(&layout, &dc, &gdiplus, &factory, dark, &path);
        println!("{}: {}x{}", path.display(), layout.width, layout.height);
    }
}

fn save_candidate_screenshot(
    layout: &Layout,
    dc: &MemoryDc,
    gdiplus: &GdiPlus,
    factory: &IWICImagingFactory,
    dark: bool,
    path: &Path,
) {
    let bitmap = Bitmap::new(dc, layout.width, layout.height);
    let matte = if dark {
        COLORREF(0x1a1a1a)
    } else {
        COLORREF(0xccc5bb)
    };
    layout
        .paint(
            dc.0,
            gdiplus,
            Palette::standard(dark, system_accent()),
            None,
            Some(matte),
        )
        .unwrap();
    save_png(
        factory,
        path,
        layout.width as u32,
        layout.fonts.dpi,
        &bitmap,
    );
}

fn xiaohe() -> InputMode {
    InputMode::Shuangpin {
        scheme_id: "xiaohe".into(),
    }
}
