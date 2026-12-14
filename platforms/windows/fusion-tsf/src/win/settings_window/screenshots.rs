use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};

use super::*;
use crate::settings::{CandidateSize, tests::Scratch};

#[test]
fn guide_arguments_activate_the_existing_window_on_the_guide_page() {
    let scratch = Scratch::new();
    let path = scratch.store().ensure_file().unwrap().to_owned();
    let _apartment = Apartment::new().unwrap();
    let form = Form::new(Paths::new(Some(path.into_os_string())).unwrap()).unwrap();
    let class = w!("FusionIme.GuideActivationTest");
    let window = create_window(class, &form).unwrap();
    assert_eq!(form.ui.borrow().page, Page::Input);
    let arguments = SettingsArguments::parse(["--page".into(), "guide".into()]).unwrap();
    assert!(activate_existing(class, arguments.page));
    let mut message = MSG::default();
    unsafe {
        assert!(
            PeekMessageW(
                &mut message,
                Some(window.hwnd),
                ACTIVATE,
                ACTIVATE,
                PM_REMOVE
            )
            .as_bool()
        );
        DispatchMessageW(&message);
    }
    assert_eq!(form.ui.borrow().page, Page::Guide);
    assert!(unsafe { IsWindowVisible(window.hwnd) }.as_bool());
    let mut title = [0; 64];
    let written = unsafe { GetWindowTextW(window.hwnd, &mut title) } as usize;
    assert_eq!(
        String::from_utf16_lossy(&title[..written]),
        "融合输入法设置 — 使用指南"
    );

    form.ui.borrow_mut().relayout(
        144,
        704.0,
        452.0,
        &form.graphics,
        form.settings.borrow().current().0,
    );
    let key = |key| assert!(form.keyboard(window.hwnd, key, false, false, false));
    let max_scroll = form.ui.borrow().layout.max_scroll();
    key(VK_NEXT);
    assert!((0.0..max_scroll).contains(&form.ui.borrow().scroll));
    assert!(form.ui.borrow().scroll > 0.0);
    key(VK_END);
    assert_eq!(form.ui.borrow().scroll, max_scroll);
    key(VK_HOME);
    assert_eq!(form.ui.borrow().scroll, 0.0);
}

#[test]
fn settings_window_keyboard_saves_and_reloads_on_activation() {
    let scratch = Scratch::new();
    scratch.external_save(r#"{"candidate_size":"large","future":42}"#, 1);
    let path = scratch.store().ensure_file().unwrap().to_owned();
    let _apartment = Apartment::new().unwrap();
    let form = Form::new(Paths::new(Some(path.clone().into_os_string())).unwrap()).unwrap();
    let window = create_window(w!("FusionIme.SettingsControlTest"), &form).unwrap();
    let hwnd = window.hwnd;
    let key = |key| assert!(form.keyboard(hwnd, key, false, false, false));

    // Select a different scheme with the popup, then cancel a second change.
    for _ in 0..Page::ALL.len() {
        key(VK_TAB);
    }
    assert_eq!(form.ui.borrow().focus, Target::Select(Dropdown::Scheme));
    key(VK_RETURN);
    key(VK_DOWN);
    key(VK_RETURN);
    key(VK_SPACE);
    key(VK_DOWN);
    key(VK_ESCAPE);
    assert!(form.ui.borrow().list.is_none());
    assert!(unsafe { IsWindow(Some(hwnd)) }.as_bool());
    assert_eq!(
        Dropdown::Scheme.selection(form.settings.borrow().current().0),
        1
    );
    key(VK_TAB);
    key(VK_SPACE);
    assert!(!form.settings.borrow().current().0.keys.japanese);
    for (check, field) in [
        (Check::PagingArrows, "paging_arrows"),
        (Check::PagingMinusEqual, "paging_minus_equal"),
        (Check::PagingBrackets, "paging_brackets"),
    ] {
        form.ui.borrow_mut().focus(Target::Toggle(check), true);
        key(VK_SPACE);
        let fields: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(fields[field], false);
    }

    // Ctrl+Tab changes page; Shift+Tab reaches the last control in reverse order.
    assert!(form.keyboard(hwnd, VK_TAB, true, false, false));
    assert_eq!(form.ui.borrow().page, Page::Candidates);
    let mut title = [0; 64];
    let written = unsafe { GetWindowTextW(hwnd, &mut title) } as usize;
    assert_eq!(
        String::from_utf16_lossy(&title[..written]),
        "融合输入法设置 — 候选"
    );
    for _ in 1..Page::ALL.len() {
        key(VK_TAB);
    }
    assert_eq!(form.ui.borrow().focus, Target::Size(2));
    assert!(form.keyboard(hwnd, VK_TAB, false, true, false));
    assert_eq!(form.ui.borrow().focus, Target::Nav(Page::About));
    key(VK_TAB);
    key(VK_RIGHT);
    let mut reader = scratch.store();
    reader.refresh().unwrap();
    assert_eq!(reader.current().0.candidate_size, CandidateSize::ExtraLarge);
    let fields: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(fields["future"], 42);

    scratch.external_save(
        r#"{"candidate_size":"small","japanese":true,"future":42}"#,
        2,
    );
    unsafe { SendMessageW(hwnd, WM_ACTIVATE, Some(WPARAM(WA_ACTIVE as usize)), None) };
    assert_eq!(form.ui.borrow().focus, Target::Size(0));
    assert!(form.settings.borrow().current().0.keys.japanese);
    key(VK_ESCAPE);
    assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
}

#[test]
fn settings_window_pointer_and_scrollbar_reach_the_last_control() {
    let scratch = Scratch::new();
    let path = scratch.store().ensure_file().unwrap().to_owned();
    let _apartment = Apartment::new().unwrap();
    let form = Form::new(Paths::new(Some(path.into_os_string())).unwrap()).unwrap();
    let window = create_window(w!("FusionIme.SettingsPointerTest"), &form).unwrap();
    let hwnd = window.hwnd;
    form.ui.borrow_mut().relayout(
        144,
        704.0,
        452.0,
        &form.graphics,
        form.settings.borrow().current().0,
    );
    let (x, y, bottom) = {
        let ui = form.ui.borrow();
        let (track, thumb) = ui.layout.scrollbar(0.0).unwrap();
        (thumb.x + 1.0, thumb.center_y(), track.bottom())
    };
    form.pointer_down(hwnd, x, y);
    form.pointer_move(hwnd, x, bottom);
    form.pointer_up(hwnd, x, bottom);
    let last = Target::Button(Action::ImportAuxiliary);
    let ui = form.ui.borrow();
    assert_eq!(ui.scroll, ui.layout.max_scroll());
    let bounds = ui.layout.bounds(last, ui.scroll).unwrap();
    assert_eq!(
        ui.hit(bounds.x + 1.0, bounds.center_y()),
        Hit::Control(last)
    );
    drop(ui);

    form.open_page(hwnd, Page::Fuzzy, false);
    let click = |target| {
        let r = form.ui.borrow().layout.bounds(target, 0.0).unwrap();
        form.pointer_down(hwnd, r.x + 1.0, r.center_y());
        form.pointer_up(hwnd, r.x + 1.0, r.center_y());
    };
    click(Target::All(true));
    assert_eq!(
        crate::settings_form::fuzzy_count(form.settings.borrow().current().0),
        19
    );
    click(Target::Fuzzy(0));
    assert_eq!(
        crate::settings_form::fuzzy_count(form.settings.borrow().current().0),
        18
    );
    click(Target::All(false));
    assert_eq!(
        crate::settings_form::fuzzy_count(form.settings.borrow().current().0),
        0
    );
}

fn save_png(factory: &IWICImagingFactory, path: &Path, bitmap: &IWICBitmap, dpi: u32) {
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
        let mut width = 0;
        let mut height = 0;
        bitmap.GetSize(&mut width, &mut height).unwrap();
        frame.SetSize(width, height).unwrap();
        frame.SetResolution(f64::from(dpi), f64::from(dpi)).unwrap();
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format).unwrap();
        frame.WriteSource(bitmap, ptr::null()).unwrap();
        frame.Commit().unwrap();
        encoder.Commit().unwrap();
    }
}

fn render_view(factory: &IWICImagingFactory, graphics: &Graphics, view: &View<'_>, path: &Path) {
    let viewport = view.layout.viewport;
    let bitmap = unsafe {
        factory.CreateBitmap(
            pixels(viewport.right() as i32, view.dpi) as u32,
            pixels(viewport.h as i32, view.dpi) as u32,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapCacheOnLoad,
        )
    }
    .unwrap();
    let target = unsafe {
        graphics
            .factory
            .CreateWicBitmapRenderTarget(&bitmap, &paint::target_properties(view.dpi))
    }
    .unwrap();
    graphics.draw(&target, view).unwrap();
    save_png(factory, path, &bitmap, view.dpi);
}

#[test]
#[ignore = "renders the guide to FUSION_IME_HOME/screenshots/t69"]
fn render_usage_guide_screenshots() {
    use super::super::popup::theme::Palette;

    let root = PathBuf::from(std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1"));
    let dir = root.join("screenshots/t69");
    fs::create_dir_all(&dir).unwrap();
    let _apartment = Apartment::new().unwrap();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let graphics = Graphics::new().unwrap();
    let page = Page::Guide;
    let contrast = Theme::high_contrast(Palette {
        background: COLORREF(0x0),
        text: COLORREF(0xffffff),
        disabled: COLORREF(0xaaaaaa),
        accent: COLORREF(0x00ffff),
        accent_text: COLORREF(0x0),
        high_contrast: true,
        ..Palette::standard(true, COLORREF(0x00ffff))
    });
    for (name, theme, scheme) in [
        ("light", Theme::standard(false), "quanpin"),
        ("dark", Theme::standard(true), "xiaohe"),
        ("high-contrast", contrast, "weiruan"),
    ] {
        let config = serde_json::from_value(serde_json::json!({
            "scheme": scheme, "candidate_size": "extra_large"
        }))
        .unwrap();
        for (size, width, height) in [("normal", 904.0, 600.0), ("min", 704.0, 452.0)] {
            let layout = Layout::new(page, width, height, &graphics, &config);
            for (dpi, scale) in [(96, 100), (144, 150)] {
                for (position, scroll) in [
                    ("top", 0.0),
                    ("middle", layout.max_scroll() / 2.0),
                    ("bottom", layout.max_scroll()),
                ] {
                    let view = View {
                        dpi,
                        mica: false,
                        theme: &theme,
                        page,
                        layout: &layout,
                        config: &config,
                        scroll,
                        hot: Hot::default(),
                        focus: None,
                        list: None,
                        slide: None,
                        auxiliary_loaded: false,
                        dictionary: "",
                    };
                    render_view(
                        &factory,
                        &graphics,
                        &view,
                        &dir.join(format!("{name}-{scale}-{size}-{position}.png")),
                    );
                }
            }
        }
    }
    println!("{}", dir.display());
}

#[test]
fn settings_window_sets_both_icons_and_reloads_them_for_dpi_changes() {
    use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;

    let scratch = Scratch::new();
    let path = scratch.store().ensure_file().unwrap().to_owned();
    let _apartment = Apartment::new().unwrap();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let form = Form::new(Paths::new(Some(path.into_os_string())).unwrap()).unwrap();
    let window = create_window(w!("FusionIme.SettingsIconTest"), &form).unwrap();
    let hwnd = window.hwnd;
    #[cfg(target_pointer_width = "32")]
    use windows::Win32::UI::WindowsAndMessaging::GetClassLongW as GetClassLongPtrW;
    assert_ne!(unsafe { GetClassLongPtrW(hwnd, GCLP_HICON) }, 0);
    assert_ne!(unsafe { GetClassLongPtrW(hwnd, GCLP_HICONSM) }, 0);

    let check = |dpi| {
        for (kind, x, y) in [
            (ICON_BIG, SM_CXICON, SM_CYICON),
            (ICON_SMALL, SM_CXSMICON, SM_CYSMICON),
        ] {
            let icon = unsafe { SendMessageW(hwnd, WM_GETICON, Some(WPARAM(kind as usize)), None) };
            assert_ne!(icon.0, 0);
            let bitmap = unsafe { factory.CreateBitmapFromHICON(HICON(icon.0 as *mut _)) }.unwrap();
            let (mut width, mut height) = (0, 0);
            unsafe { bitmap.GetSize(&mut width, &mut height) }.unwrap();
            assert_eq!(width, unsafe { GetSystemMetricsForDpi(x, dpi) } as u32);
            assert_eq!(height, unsafe { GetSystemMetricsForDpi(y, dpi) } as u32);
        }
    };
    check(dpi(hwnd));
    let rect = RECT {
        left: 0,
        top: 0,
        right: WIDTH,
        bottom: HEIGHT,
    };
    unsafe {
        SendMessageW(
            hwnd,
            WM_DPICHANGED,
            Some(WPARAM(144 | (144 << 16))),
            Some(LPARAM(ptr::from_ref(&rect) as isize)),
        );
    }
    check(144);
}

#[test]
#[ignore = "renders the settings pages and interaction states to FUSION_IME_HOME/screenshots/t49"]
fn render_settings_window_screenshots() {
    render_settings_screenshots("screenshots/t49", true);
}

#[test]
#[ignore = "renders the settings pages to FUSION_IME_HOME/screenshots/t53/after"]
fn render_t53_settings_screenshots() {
    render_settings_screenshots("screenshots/t53/after", false);
}

#[test]
#[ignore = "renders paging settings and guide to FUSION_IME_HOME/screenshots/t76"]
fn render_t76_paging_screenshots() {
    render_settings_section_screenshots("screenshots/t76", "翻页", crate::guide::PAGING.title);
}

#[test]
#[ignore = "renders punctuation settings and guide to FUSION_IME_HOME/screenshots/t78"]
fn render_t78_punctuation_screenshots() {
    render_settings_section_screenshots(
        "screenshots/t78",
        "切换和标点",
        crate::guide::PUNCTUATION.title,
    );
}

fn render_settings_section_screenshots(folder: &str, heading: &str, guide_title: &str) {
    use super::layout::Item;
    use crate::settings_form::Row;

    let root = PathBuf::from(std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1"));
    let dir = root.join(folder);
    fs::create_dir_all(&dir).unwrap();
    let _apartment = Apartment::new().unwrap();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let graphics = Graphics::new().unwrap();
    let config = Config::default();
    for (size, width, height) in [("normal", 920.0, 600.0), ("min", 704.0, 452.0)] {
        for (name, page) in [("input", Page::Input), ("guide", Page::Guide)] {
            let layout = Layout::new(page, width, height, &graphics, &config);
            let top = match page {
                Page::Input => layout.items.iter().find_map(|item| match item {
                    Item::Heading(title, bounds) if *title == heading => Some(bounds.y),
                    _ => None,
                }),
                Page::Guide => layout
                    .items
                    .iter()
                    .zip(page.rows())
                    .find_map(|(item, row)| match (item, row) {
                        (Item::Guide(card), Row::Guide(group)) if group.title == guide_title => {
                            Some(card.bounds.y)
                        }
                        _ => None,
                    }),
                _ => unreachable!(),
            }
            .unwrap();
            let scroll = (top - 32.0).clamp(0.0, layout.max_scroll());
            for (color, dark) in [("light", false), ("dark", true)] {
                let view = View {
                    dpi: 96,
                    mica: false,
                    theme: &Theme::standard(dark),
                    page,
                    layout: &layout,
                    config: &config,
                    scroll,
                    hot: Hot::default(),
                    focus: None,
                    list: None,
                    slide: None,
                    auxiliary_loaded: false,
                    dictionary: "",
                };
                render_view(
                    &factory,
                    &graphics,
                    &view,
                    &dir.join(format!("{name}-{color}-{size}.png")),
                );
            }
        }
    }
    println!("{}", dir.display());
}

fn render_settings_screenshots(folder: &str, interactions: bool) {
    let root = PathBuf::from(std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1"));
    let dir = root.join(folder);
    fs::create_dir_all(&dir).unwrap();
    let _apartment = Apartment::new().unwrap();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let graphics = Graphics::new().unwrap();
    let scratch = Scratch::new();
    scratch.external_save(
        r#"{"scheme":"xiaohe","fuzzy":["z-zh","an-ang","fo-huo"],"candidate_size":"medium"}"#,
        1,
    );
    let mut store = scratch.store();
    store.refresh().unwrap();
    let config = store.current().0;
    let dict = root.join("dict");
    let dictionary = format!(
        "{} · {}",
        dict.display(),
        if dict.is_dir() {
            "目录存在"
        } else {
            "目录不存在"
        }
    );

    let render = |page, dark, dpi, name: &str, focus, list| {
        // Render the client area. The caption, frame, and Mica are DWM surfaces.
        let (width, height) = (WIDTH, HEIGHT - 40);
        let view = View {
            dpi,
            mica: false,
            theme: &Theme::standard(dark),
            page,
            layout: &Layout::new(page, width as f32, height as f32, &graphics, config),
            config,
            scroll: 0.0,
            hot: Hot::default(),
            focus,
            list,
            slide: None,
            auxiliary_loaded: false,
            dictionary: &dictionary,
        };
        render_view(&factory, &graphics, &view, &dir.join(format!("{name}.png")));
    };

    let names = ["input", "candidates", "fuzzy", "privacy", "guide", "about"];
    for (page, name) in Page::ALL.into_iter().zip(names) {
        render(page, false, 96, &format!("{name}-light-100"), None, None);
        render(page, true, 96, &format!("{name}-dark-100"), None, None);
    }
    render(Page::Input, false, 144, "input-light-150", None, None);
    render(Page::Fuzzy, true, 144, "fuzzy-dark-150", None, None);
    if interactions {
        render(
            Page::Input,
            false,
            96,
            "input-dropdown",
            None,
            Some(OpenList {
                dropdown: Dropdown::Scheme,
                cursor: Dropdown::Scheme.selection(config),
                hovered: None,
                from_keyboard: false,
            }),
        );
        render(
            Page::Input,
            true,
            96,
            "input-toggle-focus",
            Some(Target::Toggle(Check::Japanese)),
            None,
        );
    } else {
        render(Page::About, true, 144, "about-dark-150", None, None);
    }
    println!("{}", dir.display());
}
