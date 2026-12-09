use std::os::windows::ffi::OsStrExt;
use std::ptr;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, RPC_E_CHANGED_MODE};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::HKL;
use windows::Win32::UI::TextServices::*;
use windows::core::{GUID, HSTRING, PCWSTR, Result, w};

use super::{CLSID, LANGUAGE_ID, NAME, PROFILE, module_path, note_error};

const CATEGORIES: [GUID; 4] = [
    GUID_TFCAT_TIP_KEYBOARD,
    GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER,
    GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT,
    GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT,
];
const CLSID_PARENT: PCWSTR = w!(r"Software\Classes\CLSID");
const COM_VIEW: REG_SAM_FLAGS = if cfg!(target_pointer_width = "64") {
    KEY_WOW64_64KEY
} else {
    KEY_WOW64_32KEY
};

struct ComApartment(bool);

impl ComApartment {
    fn enter() -> Result<Self> {
        let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if result == RPC_E_CHANGED_MODE {
            return Ok(Self(false));
        }
        result.ok()?;
        Ok(Self(true))
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

struct RegistryKey(HKEY);

impl Drop for RegistryKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn clsid_key() -> String {
    format!(r"Software\Classes\CLSID\{{{CLSID:?}}}")
}

fn server_key_exists() -> Result<bool> {
    let mut key = HKEY::default();
    let result = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(clsid_key()),
            None,
            KEY_QUERY_VALUE | COM_VIEW,
            &mut key,
        )
    };
    if result == ERROR_FILE_NOT_FOUND || result == ERROR_PATH_NOT_FOUND {
        return Ok(false);
    }
    result.ok()?;
    drop(RegistryKey(key));
    Ok(true)
}

fn change_server_key(path: &[u16]) -> Result<()> {
    let inproc = HSTRING::from(format!(r"{}\InprocServer32", clsid_key()));
    let mut key = RegistryKey(HKEY::default());
    unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            &inproc,
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | COM_VIEW,
            None,
            &mut key.0,
            None,
        )
        .ok()?;
        set_string(key.0, PCWSTR::null(), path)?;
        let apartment: Vec<u16> = "Apartment".encode_utf16().chain([0]).collect();
        set_string(key.0, w!("ThreadingModel"), &apartment)?;
    }
    Ok(())
}

unsafe fn set_string(key: HKEY, name: PCWSTR, value: &[u16]) -> Result<()> {
    let bytes =
        unsafe { std::slice::from_raw_parts(value.as_ptr().cast::<u8>(), size_of_val(value)) };
    unsafe { RegSetValueExW(key, name, None, REG_SZ, Some(bytes)).ok() }
}

fn remove_server_key() -> Result<()> {
    let mut parent = RegistryKey(HKEY::default());
    unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            CLSID_PARENT,
            None,
            KEY_ALL_ACCESS | COM_VIEW,
            &mut parent.0,
        )
        .ok()?;
    }
    let key = HSTRING::from(format!("{{{CLSID:?}}}"));
    let result = unsafe { RegDeleteTreeW(parent.0, &key) };
    if result == ERROR_FILE_NOT_FOUND || result == ERROR_PATH_NOT_FOUND {
        return Ok(());
    }
    result.ok()
}

fn profile_icon(dll_path: &[u16]) -> (&[u16], u32) {
    // ExtractIcon index 0 addresses the first icon group in the DLL.
    (dll_path.strip_suffix(&[0]).unwrap_or(dll_path), 0)
}

pub fn register() -> Result<()> {
    let path: Vec<u16> = module_path()?
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    // Both architectures have their own COM server. TSF shares the language
    // profile, so its registration and icon belong to the native x64 DLL.
    if cfg!(target_pointer_width = "32") {
        let result = change_server_key(&path);
        if result.is_err() {
            note_error("rollback-server-key", remove_server_key());
        }
        return result;
    }
    let _apartment = ComApartment::enter()?;
    let profiles: ITfInputProcessorProfileMgr =
        unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)? };
    let categories: ITfCategoryMgr =
        unsafe { CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)? };
    let (icon_path, icon_index) = profile_icon(&path);
    let description: Vec<u16> = NAME.encode_utf16().collect();
    let fresh_install = !server_key_exists()?;
    let mut profile_registered = false;
    let mut categories_registered = 0;
    let result = (|| unsafe {
        change_server_key(&path)?;
        profiles.RegisterProfile(
            &CLSID,
            LANGUAGE_ID,
            &PROFILE,
            &description,
            icon_path,
            icon_index,
            HKL(ptr::null_mut()),
            0,
            true,
            0,
        )?;
        profile_registered = true;
        for category in &CATEGORIES {
            categories.RegisterCategory(&CLSID, category, &CLSID)?;
            categories_registered += 1;
        }
        Ok(())
    })();
    if result.is_err() && fresh_install {
        for category in &CATEGORIES[..categories_registered] {
            note_error("rollback-category", unsafe {
                categories.UnregisterCategory(&CLSID, category, &CLSID)
            });
        }
        if profile_registered {
            note_error("rollback-profile", unsafe {
                profiles.UnregisterProfile(&CLSID, LANGUAGE_ID, &PROFILE, 0)
            });
        }
        note_error("rollback-server-key", remove_server_key());
    }
    result
}

pub fn unregister() -> Result<()> {
    if !server_key_exists()? {
        return Ok(());
    }
    if cfg!(target_pointer_width = "32") {
        return remove_server_key();
    }
    let _apartment = ComApartment::enter()?;
    // Attempt each independent removal even if one operation fails.
    let categories_result = (|| {
        let categories: ITfCategoryMgr =
            unsafe { CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)? };
        let mut result = Ok(());
        for category in &CATEGORIES {
            result = unsafe { categories.UnregisterCategory(&CLSID, category, &CLSID) }.and(result);
        }
        result
    })();
    let profile_result = (|| {
        let profiles: ITfInputProcessorProfileMgr = unsafe {
            CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)?
        };
        unsafe { profiles.UnregisterProfile(&CLSID, LANGUAGE_ID, &PROFILE, 0) }
    })();
    let server_result = remove_server_key();
    profile_result.and(categories_result).and(server_result)
}

#[cfg(test)]
mod tests {
    #[test]
    fn profile_icon_uses_the_full_dll_path_and_first_group() {
        let path: Vec<_> = r"C:\测试 目录\fusion_tsf.dll"
            .encode_utf16()
            .chain([0])
            .collect();
        let (icon_path, index) = super::profile_icon(&path);
        assert_eq!(icon_path, &path[..path.len() - 1]);
        assert_eq!(index, 0);
    }

    #[test]
    fn registration_path_has_a_braced_clsid() {
        assert_eq!(
            super::clsid_key().to_ascii_uppercase(),
            r"SOFTWARE\CLASSES\CLSID\{DA600E2B-9E3B-422C-B7BE-3E29851D9631}"
        );
    }
}
