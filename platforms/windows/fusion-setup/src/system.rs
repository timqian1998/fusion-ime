use std::ffi::OsString;
use std::io::{self, Write};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::SystemServices::ACCESS_ALLOWED_ACE_TYPE;
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::Shell::*;
use windows::core::{GUID, HSTRING, Interface, PCWSTR};

use crate::{Result, files, ui};

const UNINSTALL_PARENT: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_SUBKEY: &str = "Fusion IME";
const UNINSTALL_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Fusion IME";
const COM_KEY: &str =
    r"SOFTWARE\Classes\CLSID\{DA600E2B-9E3B-422C-B7BE-3E29851D9631}\InprocServer32";
const CLSID_PARENT: &str = r"SOFTWARE\Classes\CLSID";
const CLSID_SUBKEY: &str = "{DA600E2B-9E3B-422C-B7BE-3E29851D9631}";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    X64,
    X86,
}

impl View {
    fn flag(self) -> REG_SAM_FLAGS {
        match self {
            Self::X64 => KEY_WOW64_64KEY,
            Self::X86 => KEY_WOW64_32KEY,
        }
    }

    pub fn dll(self, root: &Path) -> PathBuf {
        root.join(match self {
            Self::X64 => "fusion_tsf.dll",
            Self::X86 => "x86/fusion_tsf.dll",
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Value {
    Text(OsString),
    Number(u32),
}

trait Registry {
    fn write(&self, view: View, key: &str, name: &str, value: Value) -> Result<()>;
    fn delete(&self, view: View, key: &str, child: &str) -> Result<()>;
}

fn add_application(registry: &impl Registry, root: &Path, size: u64) -> Result<()> {
    let setup = root.join("fusion-setup.exe");
    let values = [
        ("DisplayName", Value::Text(ui::NAME.into())),
        ("Publisher", Value::Text("Fusion IME".into())),
        (
            "DisplayVersion",
            Value::Text(env!("CARGO_PKG_VERSION").into()),
        ),
        ("InstallLocation", Value::Text(root.as_os_str().to_owned())),
        (
            "DisplayIcon",
            Value::Text(format!("{},0", root.join("fusion-settings.exe").display()).into()),
        ),
        (
            "UninstallString",
            Value::Text(format!("\"{}\" --uninstall", setup.display()).into()),
        ),
        ("EstimatedSize", Value::Number(size.div_ceil(1024) as u32)),
        ("NoModify", Value::Number(1)),
        ("NoRepair", Value::Number(1)),
    ];
    for (name, value) in values {
        registry.write(View::X64, UNINSTALL_KEY, name, value)?;
    }
    Ok(())
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }
}

struct MachineRegistry;

impl Registry for MachineRegistry {
    fn write(&self, view: View, key: &str, name: &str, value: Value) -> Result<()> {
        let mut handle = Key(HKEY::default());
        let name = HSTRING::from(name);
        unsafe {
            RegCreateKeyExW(
                HKEY_LOCAL_MACHINE,
                &HSTRING::from(key),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE | view.flag(),
                None,
                &mut handle.0,
                None,
            )
            .ok()?;
            let (kind, bytes) = match value {
                Value::Text(text) => {
                    let text = HSTRING::from(text.as_os_str());
                    let data =
                        std::slice::from_raw_parts(text.as_ptr().cast(), (text.len() + 1) * 2);
                    (REG_SZ, data.to_vec())
                }
                Value::Number(number) => (REG_DWORD, number.to_le_bytes().to_vec()),
            };
            RegSetValueExW(handle.0, &name, None, kind, Some(&bytes)).ok()?;
        }
        Ok(())
    }

    fn delete(&self, view: View, key: &str, child: &str) -> Result<()> {
        let mut handle = Key(HKEY::default());
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                &HSTRING::from(key),
                None,
                KEY_ALL_ACCESS | view.flag(),
                &mut handle.0,
            )
        };
        if missing(status) {
            return Ok(());
        }
        status.ok()?;
        let status = unsafe { RegDeleteTreeW(handle.0, &HSTRING::from(child)) };
        if !missing(status) {
            status.ok()?;
        }
        Ok(())
    }
}

fn missing(status: WIN32_ERROR) -> bool {
    status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND
}

pub fn registered(view: View) -> Result<Option<PathBuf>> {
    let mut handle = Key(HKEY::default());
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            &HSTRING::from(COM_KEY),
            None,
            KEY_QUERY_VALUE | view.flag(),
            &mut handle.0,
        )
    };
    if missing(status) {
        return Ok(None);
    }
    status.ok()?;
    let mut buffer = vec![0u16; 32768];
    let mut len = size_of_val(buffer.as_slice()) as u32;
    let status = unsafe {
        RegGetValueW(
            handle.0,
            PCWSTR::null(),
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut len),
        )
    };
    if missing(status) {
        return Ok(None);
    }
    status.ok()?;
    Ok(Some(registry_path(&buffer, len)?))
}

fn registry_path(buffer: &[u16], bytes: u32) -> Result<PathBuf> {
    let bytes = bytes as usize;
    // RegGetValueW reports the number of bytes written, including the terminator.
    if bytes.is_multiple_of(size_of::<u16>())
        && let Some(path) = buffer
            .get(..bytes / size_of::<u16>())
            .and_then(|data| data.strip_suffix(&[0]))
        && !path.is_empty()
        && !path.contains(&0)
    {
        return Ok(OsString::from_wide(path).into());
    }
    Err("RegGetValueW: invalid InprocServer32 path".into())
}

pub fn same_path(left: &Path, right: &Path) -> bool {
    left.components()
        .map(|part| part.as_os_str().to_ascii_lowercase())
        .eq(right
            .components()
            .map(|part| part.as_os_str().to_ascii_lowercase()))
}

pub fn restore_com(view: View, previous: Option<&Path>) -> Result<()> {
    restore_com_with(&MachineRegistry, view, previous)
}

fn restore_com_with(registry: &impl Registry, view: View, previous: Option<&Path>) -> Result<()> {
    if let Some(path) = previous {
        registry.write(view, COM_KEY, "", Value::Text(path.as_os_str().to_owned()))?;
        registry.write(
            view,
            COM_KEY,
            "ThreadingModel",
            Value::Text("Apartment".into()),
        )
    } else {
        // The path was absent before registration. Only remove this IME's class.
        registry.delete(view, CLSID_PARENT, CLSID_SUBKEY)
    }
}

fn read_system_directory(api: &str, read: impl Fn(&mut [u16]) -> u32) -> Result<PathBuf> {
    // GetSystemWow64DirectoryW can fail to write at 32,768 UTF-16 units.
    const MAX_BUFFER: usize = 32_767;
    let mut buffer = vec![0u16; MAX_PATH as usize];
    loop {
        let length = read(&mut buffer) as usize;
        if length == 0 {
            return Err(format!("{api}: {}", windows::core::Error::from_thread()).into());
        }
        if length > buffer.len() && length <= MAX_BUFFER {
            // A required size includes the terminating NUL. A written length excludes it.
            buffer = vec![0; length];
            continue;
        }
        if length >= buffer.len() || buffer[length] != 0 || buffer[..length].contains(&0) {
            return Err(format!("{api}: invalid system directory length or NUL terminator").into());
        }
        let directory = PathBuf::from(OsString::from_wide(&buffer[..length]));
        if !directory.is_absolute() {
            return Err(format!("{api}: system directory is not an absolute path").into());
        }
        return Ok(directory);
    }
}

fn regsvr32_path(view: View) -> Result<PathBuf> {
    let directory = match view {
        View::X64 => read_system_directory("GetSystemDirectoryW", |buffer| unsafe {
            GetSystemDirectoryW(Some(buffer))
        }),
        View::X86 => read_system_directory("GetSystemWow64DirectoryW", |buffer| unsafe {
            GetSystemWow64DirectoryW(Some(buffer))
        }),
    }?;
    Ok(directory.join("regsvr32.exe"))
}

pub fn register(view: View, dll: &Path, uninstall: bool) -> Result<()> {
    let program = regsvr32_path(view)?;
    let mut args = vec![OsString::from("/s")];
    if uninstall {
        args.push("/u".into());
    }
    args.push(dll.as_os_str().to_owned());
    let status = Command::new(program)
        .args(args)
        .creation_flags(0x0800_0000)
        .status()?;
    if !status.success() {
        return Err(format!("{} {} ({status})", ui::REGISTER_FAILED, dll.display()).into());
    }
    Ok(())
}

pub fn require_x64() -> Result<()> {
    let mut info = SYSTEM_INFO::default();
    unsafe { GetNativeSystemInfo(&mut info) };
    if unsafe { info.Anonymous.Anonymous.wProcessorArchitecture } == PROCESSOR_ARCHITECTURE_AMD64 {
        Ok(())
    } else {
        Err(ui::WRONG_ARCH.into())
    }
}

pub fn known_folder(id: &GUID) -> Result<PathBuf> {
    unsafe {
        let value = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let path = OsString::from_wide(value.as_wide()).into();
        CoTaskMemFree(Some(value.0.cast()));
        Ok(path)
    }
}

pub fn install_root() -> Result<PathBuf> {
    Ok(known_folder(&FOLDERID_ProgramFiles)?.join("Fusion IME"))
}

fn shortcut_path() -> Result<PathBuf> {
    Ok(known_folder(&FOLDERID_CommonPrograms)?.join(ui::SHORTCUT))
}

pub fn check_system() -> Result<()> {
    require_x64()?;
    let mut output = io::stdout().lock();
    for (view, label) in [(View::X64, "x64"), (View::X86, "x86")] {
        let program = regsvr32_path(view)?;
        if !program.is_file() {
            return Err(format!(
                "{label} regsvr32.exe was not found at {}",
                program.display()
            )
            .into());
        }
        let directory = program.parent().ok_or(ui::INVALID_PATH)?;
        writeln!(output, "system_directory_{label}={}", directory.display())?;
        writeln!(output, "regsvr32_{label}={}", program.display())?;
        match registered(view).map_err(|error| format!("{label} InprocServer32: {error}"))? {
            Some(path) => writeln!(output, "registered_{label}={}", path.display())?,
            None => writeln!(output, "registered_{label}=absent")?,
        }
    }

    let root = install_root()?;
    let shortcut = shortcut_path()?;
    for (label, path) in [("program_files", &root), ("common_programs", &shortcut)] {
        let folder = path
            .parent()
            .filter(|folder| folder.is_absolute() && folder.is_dir())
            .ok_or_else(|| format!("Invalid {label} Known Folder for {}", path.display()))?;
        writeln!(output, "{label}={}", folder.display())?;
    }
    writeln!(output, "install_root={}", root.display())?;
    writeln!(output, "shortcut={}", shortcut.display())?;
    writeln!(output, "installed={}", files::installed(&root)?)?;
    Ok(())
}

pub(crate) struct ComApartment;

impl ComApartment {
    pub(crate) fn new() -> windows::core::Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub fn publish(root: &Path, size: u64) -> Result<()> {
    add_application(&MachineRegistry, root, size)?;
    let settings = root.join("fusion-settings.exe");
    let path = shortcut_path()?;
    files::plain(&path, false)?;
    let _com = ComApartment::new()?;
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let settings = HSTRING::from(settings.as_os_str());
        link.SetPath(&settings)?;
        link.SetWorkingDirectory(&HSTRING::from(root.as_os_str()))?;
        link.SetIconLocation(&settings, 0)?;
        let persist = link.cast::<IPersistFile>()?;
        persist.Save(&HSTRING::from(path.as_os_str()), true)?;
    }
    Ok(())
}

pub fn unpublish() -> Result<()> {
    let result = remove_application(&MachineRegistry);
    let shortcut = shortcut_path()?;
    if files::plain(&shortcut, false)? {
        std::fs::remove_file(shortcut)?;
    }
    result
}

fn remove_application(registry: &impl Registry) -> Result<()> {
    registry.delete(View::X64, UNINSTALL_PARENT, UNINSTALL_SUBKEY)
}

pub struct Lock(HANDLE);

impl Lock {
    pub fn acquire(test_root: Option<&Path>) -> Result<Self> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let name = if let Some(path) = test_root {
            let mut hash = DefaultHasher::new();
            path.as_os_str().to_ascii_lowercase().hash(&mut hash);
            format!("Local\\FusionImeSetupTest-{:x}", hash.finish())
        } else {
            "Global\\FusionImeSetup".to_owned()
        };
        let handle = unsafe { CreateMutexW(None, false, &HSTRING::from(name))? };
        let status = unsafe { WaitForSingleObject(handle, 0) };
        if !matches!(status, WAIT_OBJECT_0 | WAIT_ABANDONED) {
            let _ = unsafe { CloseHandle(handle) };
            return Err(ui::OCCUPIED.into());
        }
        Ok(Self(handle))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

pub fn schedule_delete(path: &Path) -> Result<()> {
    unsafe {
        MoveFileExW(
            &HSTRING::from(path.as_os_str()),
            PCWSTR::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        )?
    };
    Ok(())
}

struct Descriptor(PSECURITY_DESCRIPTOR);
impl Drop for Descriptor {
    fn drop(&mut self) {
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

pub fn check_application_read_access(path: &Path) -> Result<()> {
    // The built-in ALL APPLICATION PACKAGES SID is locale-independent.
    let mut sid_storage = [0u32; SECURITY_MAX_SID_SIZE as usize / 4];
    let sid = PSID(sid_storage.as_mut_ptr().cast());
    let mut sid_size = size_of_val(&sid_storage) as u32;
    let mut acl = std::ptr::null_mut();
    let mut descriptor = Descriptor(PSECURITY_DESCRIPTOR::default());
    unsafe {
        CreateWellKnownSid(WinBuiltinAnyPackageSid, None, Some(sid), &mut sid_size)?;
        GetNamedSecurityInfoW(
            &HSTRING::from(path.as_os_str()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&mut acl),
            None,
            &mut descriptor.0,
        )
        .ok()?;
        let read_execute = FILE_GENERIC_READ.0 | FILE_GENERIC_EXECUTE.0;
        if let Some(acl) = acl.as_ref() {
            for index in 0..u32::from(acl.AceCount) {
                let mut entry = std::ptr::null_mut();
                GetAce(acl, index, &mut entry)?;
                let header = &*entry.cast::<ACE_HEADER>();
                if u32::from(header.AceType) == ACCESS_ALLOWED_ACE_TYPE
                    && u32::from(header.AceFlags) & INHERIT_ONLY_ACE.0 == 0
                {
                    let ace = &*entry.cast::<ACCESS_ALLOWED_ACE>();
                    let owner = PSID((&raw const ace.SidStart).cast_mut().cast());
                    if EqualSid(owner, sid).is_ok() && ace.Mask & read_execute == read_execute {
                        return Ok(());
                    }
                }
            }
        }
    }
    Err(format!("{} {}", ui::MISSING_ACL, path.display()).into())
}

pub fn delete_current_user_data() -> Result<()> {
    let local = known_folder(&FOLDERID_LocalAppData)?.join("fusion-ime");
    let roaming = known_folder(&FOLDERID_RoamingAppData)?.join("fusion-ime");
    files::remove_user_data(&local).and_then(|()| {
        if same_path(&local, &roaming) {
            Ok(())
        } else {
            files::remove_user_data(&roaming)
        }
    })
}

pub fn remove_empty_on_reboot(root: &Path) -> Result<()> {
    for dir in [root.join("dict"), root.join("x86"), root.to_owned()] {
        if files::plain(&dir, true)? {
            // Windows deletes a scheduled directory only if it is empty at reboot.
            schedule_delete(&dir)?;
        }
    }
    Ok(())
}

pub fn test_root(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute() {
        return Err(ui::BAD_ARGUMENTS.into());
    }
    let path = std::path::absolute(path)?;
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(ui::INVALID_PATH.into());
    };
    if name.as_encoded_bytes().contains(&b':') {
        return Err(ui::INVALID_PATH.into());
    }
    let parent = parent.canonicalize()?;
    Ok(parent.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::os::windows::ffi::OsStrExt;

    #[test]
    fn regsvr32_paths_resolve_to_the_correct_system_executables() {
        for (view, suffix) in [
            (View::X64, r"system32\regsvr32.exe"),
            (View::X86, r"syswow64\regsvr32.exe"),
        ] {
            let path = regsvr32_path(view).unwrap();
            assert!(path.is_absolute() && path.is_file(), "{path:?}");
            assert!(PathBuf::from(path.as_os_str().to_ascii_lowercase()).ends_with(suffix));
            assert!(!path.as_os_str().encode_wide().any(|unit| unit == 0));
        }
    }

    #[test]
    fn system_directory_retries_with_the_reported_size() {
        let directory = format!("C:\\{}", "a".repeat(MAX_PATH as usize));
        let data: Vec<_> = directory.encode_utf16().collect();
        let path = read_system_directory("test", |buffer| {
            if buffer.len() <= data.len() {
                assert_eq!(buffer.len(), MAX_PATH as usize);
                return data.len() as u32 + 1;
            }
            assert_eq!(buffer.len(), data.len() + 1);
            buffer[..data.len()].copy_from_slice(&data);
            data.len() as u32
        })
        .unwrap();
        assert_eq!(path, Path::new(&directory));
    }

    #[test]
    fn system_directory_rejects_invalid_win32_output() {
        assert!(read_system_directory("test", |_| 0).is_err());
        // WOW64 originally returned a plausible length without writing any text.
        assert!(read_system_directory("test", |_| 20).is_err());
        assert!(read_system_directory("test", |buffer| buffer.len() as u32).is_err());
        assert!(read_system_directory("test", |_| 32_768).is_err());
        assert!(
            read_system_directory("test", |buffer| {
                buffer[..5].copy_from_slice(&[67, 58, 92, 0, 65]);
                5
            })
            .is_err()
        );
    }

    #[test]
    fn registry_path_validates_the_reported_utf16_string() {
        let path = r"C:\Fusion IME\fusion_tsf.dll";
        let mut buffer: Vec<_> = path.encode_utf16().chain([0, 77]).collect();
        let bytes = (size_of_val(buffer.as_slice()) - size_of::<u16>()) as u32;
        assert_eq!(registry_path(&buffer, bytes).unwrap(), Path::new(path));
        for invalid in [0, 1, bytes - 2, bytes + 2, bytes + 4] {
            assert!(registry_path(&buffer, invalid).is_err());
        }
        buffer[3] = 0;
        assert!(registry_path(&buffer, bytes).is_err());
    }

    #[derive(Default)]
    struct FakeRegistry {
        writes: RefCell<Vec<(View, String, String, Value)>>,
        deletes: RefCell<Vec<(View, String, String)>>,
    }
    impl Registry for FakeRegistry {
        fn write(&self, view: View, key: &str, name: &str, value: Value) -> Result<()> {
            self.writes
                .borrow_mut()
                .push((view, key.into(), name.into(), value));
            Ok(())
        }
        fn delete(&self, view: View, key: &str, child: &str) -> Result<()> {
            self.deletes
                .borrow_mut()
                .push((view, key.into(), child.into()));
            Ok(())
        }
    }

    #[test]
    fn application_registration_writes_the_display_metadata_and_uninstall_command() {
        let fake = FakeRegistry::default();
        let root = Path::new(r"C:\Program Files\Fusion IME");
        add_application(&fake, root, 1025).unwrap();
        let writes = fake.writes.into_inner();
        assert!(
            writes
                .iter()
                .all(|(view, key, _, _)| *view == View::X64 && key == UNINSTALL_KEY)
        );
        assert_eq!(
            writes
                .into_iter()
                .map(|(_, _, name, value)| (name, value))
                .collect::<Vec<_>>(),
            [
                ("DisplayName".into(), Value::Text("融合输入法".into())),
                ("Publisher".into(), Value::Text("Fusion IME".into())),
                (
                    "DisplayVersion".into(),
                    Value::Text(env!("CARGO_PKG_VERSION").into())
                ),
                (
                    "InstallLocation".into(),
                    Value::Text(root.as_os_str().to_owned())
                ),
                (
                    "DisplayIcon".into(),
                    Value::Text(r"C:\Program Files\Fusion IME\fusion-settings.exe,0".into())
                ),
                (
                    "UninstallString".into(),
                    Value::Text(
                        r#""C:\Program Files\Fusion IME\fusion-setup.exe" --uninstall"#.into()
                    )
                ),
                ("EstimatedSize".into(), Value::Number(2)),
                ("NoModify".into(), Value::Number(1)),
                ("NoRepair".into(), Value::Number(1)),
            ]
        );
    }

    #[test]
    fn registration_cleanup_and_rollback_use_the_correct_view() {
        let fake = FakeRegistry::default();
        let dev = Path::new(r"C:\Development\fusion_tsf.dll");
        restore_com_with(&fake, View::X64, Some(dev)).unwrap();
        restore_com_with(&fake, View::X86, None).unwrap();
        remove_application(&fake).unwrap();
        assert_eq!(
            fake.writes.into_inner(),
            [
                (
                    View::X64,
                    COM_KEY.into(),
                    String::new(),
                    Value::Text(dev.as_os_str().to_owned())
                ),
                (
                    View::X64,
                    COM_KEY.into(),
                    "ThreadingModel".into(),
                    Value::Text("Apartment".into())
                ),
            ]
        );
        assert_eq!(
            fake.deletes.into_inner(),
            [
                (View::X86, CLSID_PARENT.into(), CLSID_SUBKEY.into()),
                (View::X64, UNINSTALL_PARENT.into(), UNINSTALL_SUBKEY.into()),
            ]
        );
    }
}
