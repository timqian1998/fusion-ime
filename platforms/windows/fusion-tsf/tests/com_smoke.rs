#![cfg(windows)]

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::SystemTime;

use windows::Win32::Foundation::{FreeLibrary, HMODULE, S_FALSE, S_OK};
use windows::Win32::System::Com::IClassFactory;
use windows::Win32::System::LibraryLoader::{
    FindResourceW, GetProcAddress, LOAD_LIBRARY_AS_DATAFILE, LoadLibraryExW, LoadLibraryW,
    LoadResource, LockResource, SizeofResource,
};
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::{RT_GROUP_ICON, RT_MANIFEST};
use windows::core::{GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, s};

#[allow(dead_code)]
#[path = "../src/win/ids.rs"]
mod ids;

struct Library(HMODULE);

impl Drop for Library {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.0).unwrap() };
    }
}

fn test_dll() -> PathBuf {
    if let Some(path) = std::env::var_os("FUSION_TSF_TEST_DLL") {
        return PathBuf::from(path);
    }
    let test = std::env::current_exe().unwrap();
    let output = test.parent().unwrap();
    let adjacent = output.join("fusion_tsf.dll");
    if adjacent.is_file() {
        return adjacent;
    }
    // Recent Cargo versions place lib and test artifacts in separate hash directories.
    let package = output.parent().unwrap().parent().unwrap();
    assert_eq!(package.file_name().unwrap(), "fusion-tsf");
    std::fs::read_dir(package)
        .unwrap()
        .filter_map(|entry| {
            let dll = entry.ok()?.path().join("out").join("fusion_tsf.dll");
            let modified = dll
                .metadata()
                .ok()?
                .modified()
                .unwrap_or(SystemTime::UNIX_EPOCH);
            Some((modified, dll))
        })
        .max()
        .expect("Cargo did not build fusion_tsf.dll")
        .1
}

#[test]
fn settings_exe_and_tsf_dll_contain_the_brand() {
    fn resource(library: &Library, kind: PCWSTR) -> &[u8] {
        let module = Some(library.0);
        let id = PCWSTR(ptr::without_provenance(1));
        unsafe {
            let entry = FindResourceW(module, id, kind);
            assert!(!entry.is_invalid(), "resource {kind:?}, ID 1");
            let data = LockResource(LoadResource(module, entry).unwrap());
            assert!(!data.is_null());
            std::slice::from_raw_parts(data.cast(), SizeofResource(module, entry) as usize)
        }
    }

    let exe = Path::new(env!("CARGO_BIN_EXE_fusion-settings"));
    let dll = test_dll();
    let map = |path: &Path| {
        Library(
            unsafe {
                LoadLibraryExW(
                    &HSTRING::from(path.as_os_str()),
                    None,
                    LOAD_LIBRARY_AS_DATAFILE,
                )
            }
            .unwrap_or_else(|error| panic!("load {}: {error}", path.display())),
        )
    };
    let exe = map(exe);
    let dll = map(&dll);
    let group = resource(&exe, RT_GROUP_ICON);
    assert_eq!(&group[..6], &[0, 0, 1, 0, 8, 0]);
    assert_eq!(group, resource(&dll, RT_GROUP_ICON));
    let manifest = std::str::from_utf8(resource(&exe, RT_MANIFEST)).unwrap();
    assert!(manifest.contains("PerMonitorV2"));
}

#[test]
fn unregistered_dll_exports_factory_service_and_releases_objects() {
    type GetClassObject =
        unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
    type CanUnload = unsafe extern "system" fn() -> HRESULT;

    let dll = test_dll();
    assert!(
        dll.is_file(),
        "cargo did not build the cdylib at {}",
        dll.display()
    );
    let library = Library(unsafe { LoadLibraryW(&HSTRING::from(dll.as_os_str())).unwrap() });
    let factory: GetClassObject =
        unsafe { std::mem::transmute(GetProcAddress(library.0, s!("DllGetClassObject")).unwrap()) };
    let can_unload: CanUnload =
        unsafe { std::mem::transmute(GetProcAddress(library.0, s!("DllCanUnloadNow")).unwrap()) };
    unsafe {
        assert!(GetProcAddress(library.0, s!("DllRegisterServer")).is_some());
        assert!(GetProcAddress(library.0, s!("DllUnregisterServer")).is_some());
        assert_eq!(can_unload(), S_OK);
        let mut out = ptr::null_mut();
        factory(&ids::CLSID, &IClassFactory::IID, &mut out)
            .ok()
            .unwrap();
        let factory = IClassFactory::from_raw(out);
        assert_eq!(can_unload(), S_FALSE);
        factory.LockServer(true).unwrap();
        let service: ITfTextInputProcessorEx = factory.CreateInstance(None::<&IUnknown>).unwrap();
        service.cast::<ITfTextInputProcessor>().unwrap();
        service.cast::<ITfKeyEventSink>().unwrap();
        service.cast::<ITfCompositionSink>().unwrap();
        service.cast::<ITfThreadMgrEventSink>().unwrap();
        let provider: ITfDisplayAttributeProvider = service.cast().unwrap();
        let info = provider
            .GetDisplayAttributeInfo(&ids::DISPLAY_ATTRIBUTE)
            .unwrap();
        assert_eq!(info.GetGUID().unwrap(), ids::DISPLAY_ATTRIBUTE);
        let mut attr = TF_DISPLAYATTRIBUTE::default();
        info.GetAttributeInfo(&mut attr).unwrap();
        assert_eq!(attr.lsStyle, TF_LS_SOLID);
        assert_eq!(attr.bAttr, TF_ATTR_INPUT);
        let iter = provider.EnumDisplayAttributeInfo().unwrap();
        let mut values = [None, None];
        let mut fetched = 0;
        iter.Next(&mut values, &mut fetched).unwrap();
        assert_eq!(fetched, 1);
        assert_eq!(
            values[0].as_ref().unwrap().GetGUID().unwrap(),
            ids::DISPLAY_ATTRIBUTE
        );
        iter.Reset().unwrap();
        let copy = iter.Clone().unwrap();
        copy.Skip(1).unwrap();
        let mut read_again = [None];
        iter.Next(&mut read_again, &mut fetched).unwrap();
        assert_eq!(fetched, 1);
        drop((service, provider, iter, copy, values, read_again));
        factory.LockServer(false).unwrap();
        drop(factory);
        assert_eq!(can_unload(), S_FALSE);
        drop(info);
        assert_eq!(can_unload(), S_OK);
    }
}
