mod attributes;
mod composition;
mod dialogs;
mod langbar;
mod memory_status;
mod mouse;
mod popup;
mod profile;
mod resources;
mod service;
mod settings_window;

pub use settings_window::run_settings;

use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::ffi::OsStringExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::ptr;
use std::sync::{
    OnceLock,
    atomic::{AtomicUsize, Ordering::SeqCst},
};

use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, CloseHandle, E_INVALIDARG, E_POINTER,
    E_UNEXPECTED, HMODULE, HWND, S_FALSE, S_OK,
};
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TokenIsAppContainer};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::WindowsAndMessaging::{
    GWLP_USERDATA, GetWindowLongPtrW, SetWindowLongPtrW,
};
use windows::core::{
    BOOL, Error, GUID, HRESULT, IUnknown, Interface, PCWSTR, Ref, Result, implement,
};

mod ids;
use ids::{CLSID, DISPLAY_ATTRIBUTE, LANGUAGE_ID, NAME, PROFILE};

static LIVE_OBJECTS: AtomicUsize = AtomicUsize::new(0);
static SERVER_LOCKS: AtomicUsize = AtomicUsize::new(0);

struct ModuleRef;

impl ModuleRef {
    fn new() -> Self {
        LIVE_OBJECTS.fetch_add(1, SeqCst);
        Self
    }
}

impl Drop for ModuleRef {
    fn drop(&mut self) {
        LIVE_OBJECTS.fetch_sub(1, SeqCst);
    }
}

fn local_home() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|path| PathBuf::from(path).join("fusion-ime"))
}

fn roaming_home() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|path| PathBuf::from(path).join("fusion-ime"))
}

fn in_app_container() -> bool {
    static RESTRICTED: OnceLock<bool> = OnceLock::new();
    *RESTRICTED.get_or_init(|| unsafe {
        let mut token = windows::Win32::Foundation::HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return true;
        }
        let mut restricted = 0u32;
        let mut size = 0;
        let result = GetTokenInformation(
            token,
            TokenIsAppContainer,
            Some((&mut restricted as *mut u32).cast()),
            4,
            &mut size,
        );
        let _ = CloseHandle(token);
        result.is_err() || restricted != 0
    })
}

fn module_path() -> Result<PathBuf> {
    let mut buffer = vec![0; 32768];
    let length = unsafe { GetModuleFileNameW(Some(module_handle()?), &mut buffer) } as usize;
    if length == 0 || length == buffer.len() {
        return Err(Error::from_thread());
    }
    Ok(std::ffi::OsString::from_wide(&buffer[..length]).into())
}

fn install_root(path: &std::path::Path) -> Option<&std::path::Path> {
    let directory = path.parent()?;
    if path.file_name()?.eq_ignore_ascii_case("fusion_tsf.dll")
        && directory
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("x86"))
    {
        directory.parent()
    } else {
        Some(directory)
    }
}

unsafe fn set_window_data(window: HWND, data: *const c_void) {
    // windows-rs aliases SetWindowLongPtrW to SetWindowLongW on x86.
    unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, data as isize as _) };
}

unsafe fn window_data<T>(window: HWND) -> *const T {
    unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) as *const T }
}

fn log_error(operation: &'static str, code: Option<HRESULT>) {
    if in_app_container() {
        return;
    }
    // The log accepts operation names and error codes only. Logging itself must be best effort.
    drop(catch_unwind(AssertUnwindSafe(|| {
        let Some(home) = local_home() else { return };
        let directory = home.join("logs");
        if fs::create_dir_all(&directory).is_ok()
            && let Ok(mut file) = OpenOptions::new()
                .create(true)
                .append(true)
                .open(directory.join(format!("tsf-{}.log", std::process::id())))
        {
            let line = match code {
                Some(hr) => format!("{operation}: 0x{:08X}\n", hr.0 as u32),
                None => format!("{operation}\n"),
            };
            let _ = file.write_all(line.as_bytes());
        }
    })));
}

fn boundary<T>(operation: &'static str, run: impl FnOnce() -> Result<T>) -> Result<T> {
    match catch_unwind(AssertUnwindSafe(run)) {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => {
            if error.code().is_err() {
                log_error(operation, Some(error.code()));
            }
            Err(error)
        }
        Err(_) => {
            log_error(operation, None);
            log_error("panic", None);
            Err(E_UNEXPECTED.into())
        }
    }
}

fn note_error(operation: &'static str, result: Result<()>) {
    if let Err(error) = result {
        log_error(operation, Some(error.code()));
    }
}

fn module_handle() -> Result<HMODULE> {
    let mut module = HMODULE::default();
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(DllGetClassObject as *const u16),
            &mut module,
        )?;
    }
    Ok(module)
}

#[implement(IClassFactory)]
struct Factory {
    _module: ModuleRef,
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        output: *mut *mut c_void,
    ) -> Result<()> {
        boundary("CreateInstance", || unsafe {
            clear_output(output)?;
            if outer.as_ref().is_some() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            if iid.is_null() {
                return Err(E_INVALIDARG.into());
            }
            service::create().query(iid, output).ok()
        })
    }

    fn LockServer(&self, lock: BOOL) -> Result<()> {
        boundary("LockServer", || {
            if lock.as_bool() {
                SERVER_LOCKS.fetch_add(1, SeqCst);
            } else {
                SERVER_LOCKS
                    .try_update(SeqCst, SeqCst, |count| count.checked_sub(1))
                    .map_err(|_| Error::from(E_UNEXPECTED))?;
            }
            Ok(())
        })
    }
}

unsafe fn clear_output(output: *mut *mut c_void) -> Result<()> {
    if output.is_null() {
        return Err(E_POINTER.into());
    }
    unsafe { output.write(ptr::null_mut()) };
    Ok(())
}

#[unsafe(no_mangle)]
extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    output: *mut *mut c_void,
) -> HRESULT {
    boundary("DllGetClassObject", || unsafe {
        clear_output(output)?;
        if clsid.is_null() || iid.is_null() {
            return Err(E_INVALIDARG.into());
        }
        if *clsid != CLSID {
            return Err(CLASS_E_CLASSNOTAVAILABLE.into());
        }
        let factory: IClassFactory = Factory {
            _module: ModuleRef::new(),
        }
        .into();
        factory.query(iid, output).ok()
    })
    .into()
}

#[unsafe(no_mangle)]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    match boundary("DllCanUnloadNow", || {
        if LIVE_OBJECTS.load(SeqCst) == 0 && SERVER_LOCKS.load(SeqCst) == 0 {
            resources::clear_cache();
            Ok(S_OK)
        } else {
            Ok(S_FALSE)
        }
    }) {
        Ok(hr) => hr,
        Err(_) => S_FALSE,
    }
}

#[unsafe(no_mangle)]
extern "system" fn DllRegisterServer() -> HRESULT {
    boundary("DllRegisterServer", profile::register).into()
}

#[unsafe(no_mangle)]
extern "system" fn DllUnregisterServer() -> HRESULT {
    boundary("DllUnregisterServer", profile::unregister).into()
}
