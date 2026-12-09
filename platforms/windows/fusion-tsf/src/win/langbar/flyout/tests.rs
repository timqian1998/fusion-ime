use super::*;
use crate::settings::tests::Scratch;
use fusion_core::ranking::MemoryErrorCode;
use std::path::{Path, PathBuf};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;

#[test]
fn window_or_paint_failure_selects_the_native_route_once() {
    let fallback = Cell::new(0);
    let native = || fallback.set(fallback.get() + 1);
    open_or_fallback(|| Ok(()), native);
    assert_eq!(fallback.get(), 0);
    for code in [E_FAIL, E_OUTOFMEMORY] {
        open_or_fallback(|| Err(code.into()), native);
    }
    assert_eq!(fallback.get(), 2);
}

#[test]
#[ignore = "run separately to isolate native window and COM test state"]
fn hidden_windows_dispatch_keys_close_on_outside_click_and_tolerate_host_destruction() {
    let _apartment = Apartment::new();
    let _dpi = DpiContext::enter();
    let scratch = Scratch::new();
    let mut store = scratch.store();
    let path = store.ensure_file().unwrap();
    let live = Runtime::for_language_bar_test(path.parent().unwrap()).unwrap();
    let runtime = Rc::downgrade(&live);
    let indicator = Rc::new(Indicator::default());
    let host = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("Static"),
            w!(""),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap();
    let previous = Focus {
        active: host,
        ..Focus::get()
    };
    let open = || {
        let work = popup_menu::monitor_work_area(POINT::default()).unwrap();
        let point = POINT {
            x: work.right - 60,
            y: work.bottom - 2,
        };
        let flyout = Flyout::prepare(
            runtime.clone(),
            indicator.clone(),
            Presentation::load(&runtime, &indicator),
            point,
            None,
            previous,
            Instant::now(),
        )
        .unwrap();
        let rect = flyout.create_root().unwrap();
        flyout
            .root
            .set_position(rect, flyout.dpi.get(), SET_WINDOW_POS_FLAGS::default())
            .unwrap();
        flyout
    };
    let flyout = open();
    let hwnd = flyout.root.hwnd.get();
    let key = |key: VIRTUAL_KEY| unsafe {
        SendMessageW(
            hwnd,
            WM_KEYDOWN,
            Some(WPARAM(key.0 as usize)),
            Some(LPARAM(0)),
        );
    };
    key(VK_DOWN);
    key(VK_DOWN);
    key(VK_RETURN);
    key(VK_DOWN);
    key(VK_SPACE);
    store.refresh().unwrap();
    assert!(store.current().0.keys.english_mode);
    assert!(!store.current().0.keys.japanese);
    assert_eq!(flyout.root.hwnd.get(), hwnd);

    key(VK_DOWN);
    key(VK_DOWN);
    key(VK_RIGHT);
    assert_eq!(flyout.child_group.get(), Some(Group::Scheme));
    assert!(unsafe { IsWindow(Some(flyout.child.hwnd.get())) }.as_bool());
    key(VK_ESCAPE);
    assert_eq!(flyout.child_group.get(), None);
    assert!(active().is_some());
    unsafe {
        SendMessageW(
            hwnd,
            WM_LBUTTONDOWN,
            Some(WPARAM(0)),
            Some(LPARAM(0x0100fff0)),
        );
    }
    assert!(active().is_none());

    let flyout = open();
    unsafe { DestroyWindow(host).unwrap() };
    flyout.tick().unwrap();
    assert!(active().is_none());
}

struct Apartment;

impl Apartment {
    fn new() -> Self {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
        Self
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn save_png(factory: &IWICImagingFactory, path: &Path, bitmap: &IWICBitmap, dpi: u32) {
    unsafe {
        let stream = factory.CreateStream().unwrap();
        stream
            .InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)
            .unwrap();
        let encoder = factory
            .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
            .unwrap();
        encoder
            .Initialize(&stream, WICBitmapEncoderNoCache)
            .unwrap();
        let (mut frame, mut options) = (None, None);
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
        frame.WriteSource(bitmap, std::ptr::null()).unwrap();
        frame.Commit().unwrap();
        encoder.Commit().unwrap();
    }
}

#[derive(Default)]
struct Example {
    dark: bool,
    high_dpi: bool,
    submenu: Option<Group>,
    private: bool,
    warning: bool,
    japanese_off: bool,
    keyboard: bool,
}

#[test]
#[ignore = "writes nine offscreen previews to FUSION_IME_HOME/screenshots/t52"]
fn render_fluent_menu_screenshots() {
    let _apartment = Apartment::new();
    let directory =
        PathBuf::from(std::env::var_os("FUSION_IME_HOME").expect("load scripts/env.ps1"))
            .join("screenshots/t52");
    std::fs::create_dir_all(&directory).unwrap();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let graphics = Graphics::new().unwrap();

    use Group::{Dictionary, Scheme};
    let cases = [
        ("light", Example::default()),
        (
            "dark",
            Example {
                dark: true,
                ..Example::default()
            },
        ),
        (
            "scheme",
            Example {
                submenu: Some(Scheme),
                ..Example::default()
            },
        ),
        (
            "dictionary",
            Example {
                dark: true,
                submenu: Some(Dictionary),
                ..Example::default()
            },
        ),
        (
            "incognito",
            Example {
                private: true,
                submenu: Some(Dictionary),
                ..Example::default()
            },
        ),
        (
            "memory-error",
            Example {
                warning: true,
                ..Example::default()
            },
        ),
        (
            "japanese-off",
            Example {
                japanese_off: true,
                ..Example::default()
            },
        ),
        (
            "dpi-150",
            Example {
                dark: true,
                high_dpi: true,
                ..Example::default()
            },
        ),
        (
            "keyboard-focus",
            Example {
                keyboard: true,
                ..Example::default()
            },
        ),
    ];
    for (name, scenario) in cases {
        let theme = Theme::standard(scenario.dark);
        let dpi = if scenario.high_dpi { 144 } else { 96 };
        let config: Config = serde_json::from_value(serde_json::json!({
            "scheme": "xiaohe", "incognito": scenario.private, "japanese": !scenario.japanese_off,
        }))
        .unwrap();
        let menu = Menu::new(
            &config,
            scenario.warning.then_some(MemoryErrorCode::LockTimeout),
            false,
        );
        let root = Panel::new(&menu, None);
        let mut navigation = Navigation::default();
        if scenario.keyboard {
            for _ in 0..5 {
                navigation.key(Key::Next, &menu);
            }
        }
        navigation.open = scenario.submenu;

        let render = |panel: &Panel<'_>, pane| {
            let width = px(panel.bounds.w, dpi) as u32;
            let height = px(panel.bounds.h, dpi) as u32;
            let bitmap = unsafe {
                factory.CreateBitmap(
                    width,
                    height,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapCacheOnLoad,
                )
            }
            .unwrap();
            let target = unsafe {
                graphics.factory.CreateWicBitmapRenderTarget(
                    &bitmap,
                    &super::super::super::settings_window::paint::target_properties(dpi),
                )
            }
            .unwrap();
            paint::draw(
                &graphics,
                &target,
                paint::View {
                    panel,
                    pane,
                    config: &config,
                    dpi,
                    theme: &theme,
                    acrylic: false,
                    navigation: &navigation,
                    slides: &[],
                    tooltip: false,
                    child_at_left: true,
                },
            )
            .unwrap();
            (bitmap, width, height)
        };
        let (root_bitmap, width, height) = render(&root, None);
        let bitmap = if let Some(group) = scenario.submenu {
            let child = Panel::new(&menu, Some(group));
            let root_screen = Rect::new(child.bounds.w + 4.0, 0.0, root.bounds.w, root.bounds.h);
            let work = Rect::new(0.0, 0.0, root_screen.right(), root_screen.h);
            let rect = child
                .bounds
                .child_at(root_screen, root.anchor(group).unwrap(), group, work)
                .unwrap();
            let (child_bitmap, child_width, child_height) = render(&child, Some(group));
            let canvas_width = px(work.w, dpi) as u32;
            let mut canvas = vec![0; (canvas_width * height * 4) as usize];
            let mut copy = |bitmap: IWICBitmap, x: u32, y: u32, w: u32, h: u32| {
                let mut bytes = vec![0; (w * h * 4) as usize];
                unsafe { bitmap.CopyPixels(std::ptr::null(), w * 4, &mut bytes) }.unwrap();
                for (i, row) in bytes.chunks_exact((w * 4) as usize).enumerate() {
                    let offset = (((y as usize + i) * canvas_width as usize) + x as usize) * 4;
                    canvas[offset..offset + row.len()].copy_from_slice(row);
                }
            };
            copy(root_bitmap, px(root_screen.x, dpi) as u32, 0, width, height);
            copy(
                child_bitmap,
                0,
                px(rect.y, dpi) as u32,
                child_width,
                child_height,
            );
            unsafe {
                factory.CreateBitmapFromMemory(
                    canvas_width,
                    height,
                    &GUID_WICPixelFormat32bppPBGRA,
                    canvas_width * 4,
                    &canvas,
                )
            }
            .unwrap()
        } else {
            root_bitmap
        };
        save_png(
            &factory,
            &directory.join(format!("{name}.png")),
            &bitmap,
            dpi,
        );
    }
    println!("{}", directory.display());
}

#[test]
#[ignore = "times first paint on a non-activating native test window"]
fn fluent_menu_native_first_paint() {
    let _apartment = Apartment::new();
    let _dpi = DpiContext::enter();
    let mut samples = Vec::new();
    for _ in 0..7 {
        let started = Instant::now();
        let runtime = Weak::new();
        let indicator = Rc::new(Indicator::default());
        let presentation = Presentation::load(&runtime, &indicator);
        let work = popup_menu::monitor_work_area(POINT { x: 40, y: 40 }).unwrap();
        let point = POINT {
            x: work.right - 60,
            y: work.bottom - 2,
        };
        let flyout = Flyout::prepare(
            runtime,
            indicator,
            presentation,
            point,
            None,
            Focus::get(),
            started,
        )
        .unwrap();
        let result = (|| -> Result<_> {
            let rect = flyout.create_root()?;
            if flyout.animations.get() {
                set_opacity(flyout.root.hwnd.get(), 38)?;
                flyout.appearance.set(Some(Instant::now()));
            }
            flyout.root.set_position(
                flyout.animated_rect(rect),
                flyout.dpi.get(),
                SWP_SHOWWINDOW,
            )?;
            flyout.apply_frame(&flyout.root, flyout.appearance.get().is_some());
            flyout.root.invalidate();
            let hwnd = flyout.root.hwnd.get();
            let _ = unsafe { UpdateWindow(hwnd) };
            if let Some(code) = flyout.paint_error.get() {
                return Err(code.into());
            }
            let first_paint = flyout.first_paint.get().ok_or(E_FAIL)?;
            if flyout.appearance.take().is_some() {
                layered(hwnd, false)?;
                flyout.root.target.borrow_mut().take();
                flyout
                    .root
                    .set_position(rect, flyout.dpi.get(), SWP_FRAMECHANGED)?;
                flyout.apply_frame(&flyout.root, false);
                flyout.root.invalidate();
                let _ = unsafe { UpdateWindow(hwnd) };
                if let Some(code) = flyout.paint_error.get() {
                    return Err(code.into());
                }
            }
            let mut material = DWMSBT_AUTO;
            let readback = unsafe {
                DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    std::ptr::from_mut(&mut material).cast(),
                    size_of_val(&material) as u32,
                )
            };
            Ok((first_paint, flyout.root.acrylic.get(), readback, material))
        })();
        flyout.close(false);
        let (latency, acrylic, readback, material) = result.unwrap();
        if samples.is_empty() {
            println!(
                "cold first EndDraw: {:.2} ms; acrylic configured: {acrylic}; readback: {readback:?} {material:?}",
                latency.as_secs_f64() * 1000.0
            );
        }
        samples.push(latency.as_secs_f64() * 1000.0);
    }
    samples.sort_by(f64::total_cmp);
    println!("first EndDraw samples (ms): {samples:.2?}");
}

#[test]
#[ignore = "opens test windows on the interactive desktop without TSF registration"]
fn fluent_menu_window_focus_input_and_first_paint() {
    let _apartment = Apartment::new();
    let _dpi = DpiContext::enter();
    let host = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("Static"),
            w!("Fusion IME T52 test host"),
            WS_OVERLAPPEDWINDOW,
            20,
            20,
            220,
            120,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap();
    struct Host(HWND);
    impl Drop for Host {
        fn drop(&mut self) {
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }
    let host = Host(host);
    let edit = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("Edit"),
            w!(""),
            WS_CHILD | WS_VISIBLE,
            8,
            8,
            150,
            30,
            Some(host.0),
            None,
            None,
            None,
        )
    }
    .unwrap();
    unsafe {
        let _ = ShowWindow(host.0, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(host.0);
        SetFocus(Some(edit)).unwrap();
    }
    assert_eq!(
        unsafe { GetForegroundWindow() },
        host.0,
        "the test desktop must permit foreground activation"
    );

    let scratch = Scratch::new();
    let mut store = scratch.store();
    let path = store.ensure_file().unwrap();
    let runtime = Runtime::for_language_bar_test(path.parent().unwrap()).unwrap();
    let runtime = Rc::downgrade(&runtime);
    let indicator = Rc::new(Indicator::default());
    let work = popup_menu::monitor_work_area(POINT { x: 40, y: 40 }).unwrap();
    let point = POINT {
        x: work.right - 60,
        y: work.bottom - 2,
    };
    let open = || {
        let started = Instant::now();
        Flyout::open(
            runtime.clone(),
            indicator.clone(),
            Presentation::load(&runtime, &indicator),
            point,
            None,
            Focus::get(),
            started,
        )
        .unwrap();
        active().unwrap()
    };
    let send = |window, message, wparam, lparam| unsafe {
        SendMessageW(window, message, Some(wparam), Some(lparam))
    };
    let key = |window, key: VIRTUAL_KEY| {
        send(window, WM_KEYDOWN, WPARAM(key.0 as usize), LPARAM(0));
    };
    let flyout = open();
    let window = flyout.root.hwnd.get();
    let _ = unsafe { UpdateWindow(window) };
    assert_eq!(unsafe { GetFocus() }, window);
    assert_eq!(flyout.navigation.borrow().focus, None);
    println!(
        "test click to first EndDraw: {:.2} ms",
        flyout.first_paint.get().unwrap().as_secs_f64() * 1000.0
    );
    if flyout.appearance.get().is_some() {
        flyout.appearance.set(Some(Instant::now() - APPEARANCE));
        flyout.tick().unwrap();
    }
    let mut material = DWMSBT_AUTO;
    let result = unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_SYSTEMBACKDROP_TYPE,
            std::ptr::from_mut(&mut material).cast(),
            size_of_val(&material) as u32,
        )
    };
    println!(
        "DWM acrylic configured: {}, readback: {:?} {:?}",
        flyout.root.acrylic.get(),
        result,
        material
    );
    for _ in 0..3 {
        key(window, VK_DOWN);
    }
    key(window, VK_SPACE);
    store.refresh().unwrap();
    assert!(!store.current().0.keys.japanese);
    assert!(active().is_some());
    for _ in 0..2 {
        key(window, VK_DOWN);
    }
    key(window, VK_RIGHT);
    assert_eq!(flyout.child_group.get(), Some(Group::Scheme));
    key(window, VK_ESCAPE);
    assert!(active().is_some());
    assert_eq!(flyout.child_group.get(), None);
    key(window, VK_ESCAPE);
    assert!(active().is_none());
    assert_eq!(unsafe { GetFocus() }, edit);
    assert_eq!(unsafe { GetForegroundWindow() }, host.0);

    let flyout = open();
    let window = flyout.root.hwnd.get();
    send(window, WM_LBUTTONDOWN, WPARAM(0), LPARAM(0x0100fff0));
    assert!(active().is_none());
    assert_eq!(unsafe { GetFocus() }, edit);

    let flyout = open();
    unsafe { DestroyWindow(host.0).unwrap() };
    flyout.tick().unwrap();
    assert!(active().is_none());
}
