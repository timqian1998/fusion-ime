use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

use crate::{Result, payload::FILES, ui};

const DIRECTORIES: &[&str] = &["dict", "x86"];
const MARKER: &str = ".fusion-ime-installed";
const MARKER_DATA: &[u8] = b"Fusion IME\n";
const OLD_SUFFIX: &str = ".fusion-old-";

pub fn plain(path: &Path, directory: bool) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta)
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
                && if directory {
                    meta.is_dir()
                } else {
                    meta.is_file()
                } =>
        {
            Ok(true)
        }
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} {}", ui::INVALID_PATH, path.display()),
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn nonce() -> String {
    format!(
        "{:x}-{:x}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}

pub fn installed(root: &Path) -> Result<bool> {
    let marker = root.join(MARKER);
    Ok(plain(root, true)? && plain(&marker, false)? && fs::read(marker)? == MARKER_DATA)
}

fn managed() -> impl Iterator<Item = &'static str> {
    FILES.iter().copied().chain([MARKER])
}

pub fn prepare(root: &Path) -> Result<()> {
    if !plain(root, true)? {
        fs::create_dir(root)?;
    }
    for name in DIRECTORIES {
        let directory = root.join(name);
        if !plain(&directory, true)? {
            fs::create_dir(directory)?;
        }
    }
    Ok(())
}

pub struct Stage(PathBuf);

impl Stage {
    pub fn new(root: &Path) -> Result<Self> {
        let path = root.join(format!(".fusion-stage-{}", nonce()));
        fs::create_dir(&path)?;
        let stage = Self(path);
        for dir in DIRECTORIES {
            fs::create_dir(stage.0.join(dir))?;
        }
        fs::write(stage.0.join(MARKER), MARKER_DATA)?;
        Ok(stage)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        for name in managed() {
            let _ = fs::remove_file(self.0.join(name));
        }
        for dir in DIRECTORIES {
            let _ = fs::remove_dir(self.0.join(dir));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

struct Change {
    live: PathBuf,
    old: Option<PathBuf>,
    deployed: bool,
}

pub struct Changes(Vec<Change>);

impl Changes {
    pub fn apply(root: &Path, stage: Option<&Stage>) -> Result<Self> {
        let mut changes = Self(Vec::new());
        let stamp = nonce();
        for name in managed() {
            let live = root.join(name);
            let old = if plain(&live, false)? {
                let filename = live.file_name().unwrap().to_string_lossy();
                let parked = live.with_file_name(format!("{filename}{OLD_SUFFIX}{stamp}"));
                fs::rename(&live, &parked)?;
                Some(parked)
            } else {
                None
            };
            changes.0.push(Change {
                live,
                old,
                deployed: false,
            });
            if let Some(stage) = stage {
                let change = changes.0.last_mut().unwrap();
                fs::rename(stage.path().join(name), &change.live)?;
                change.deployed = true;
            }
        }
        Ok(changes)
    }

    pub fn commit(mut self, retire: impl Fn(&Path) -> Result<()>) -> Result<()> {
        // The live paths are already committed. A cleanup failure must not roll them back.
        let mut result = Ok(());
        for change in self.0.drain(..) {
            if let Some(old) = &change.old {
                result = retire(old).and(result);
            }
        }
        result
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        for change in self.0.iter().rev() {
            if change.deployed {
                let _ = fs::remove_file(&change.live);
            }
            if let Some(old) = &change.old {
                let _ = fs::rename(old, &change.live);
            }
        }
    }
}

fn parked_name(path: &Path, name: &str) -> bool {
    let Some((original, suffix)) = name.split_once(OLD_SUFFIX) else {
        return false;
    };
    let Some((pid, time)) = suffix.split_once('-') else {
        return false;
    };
    !pid.is_empty()
        && !time.is_empty()
        && pid
            .bytes()
            .chain(time.bytes())
            .all(|b| b.is_ascii_hexdigit())
        && managed().any(|entry| Path::new(entry) == path.join(original))
}

pub fn retire_parked(root: &Path, retire: impl Fn(&Path) -> Result<()>) -> Result<()> {
    for dir in ["", "x86", "dict"] {
        let path = root.join(dir);
        if !plain(&path, true)? {
            continue;
        }
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            if entry
                .file_name()
                .to_str()
                .is_some_and(|name| parked_name(Path::new(dir), name))
                && plain(&entry.path(), false)?
            {
                retire(&entry.path())?;
            }
        }
    }
    Ok(())
}

pub fn retire_file(path: &Path, schedule: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        // Sharing/access failures can occur for in-use executables and mapped files.
        Err(error) if matches!(error.raw_os_error(), Some(5 | 32)) => schedule(path),
        Err(error) => Err(error.into()),
    }
}

pub fn remove_empty(root: &Path) {
    for name in DIRECTORIES {
        let _ = fs::remove_dir(root.join(name));
    }
    let _ = fs::remove_dir(root);
}

const USER_FILES: &[&str] = &[
    "settings.json",
    "settings.lock",
    "aux_xiaohe.tsv",
    "memory.log",
    "memory.log.lock",
    "memory.log.tmp",
    "memory.log.compact.lock",
    "memory.log.compact.tmp",
    "memory.log.sync-id",
    "memory.log.sync-id.tmp",
];

pub fn remove_user_data(home: &Path) -> Result<()> {
    if !plain(home, true)? {
        return Ok(());
    }
    let mut result = Ok(());
    let remove = |path: &Path| -> Result<()> {
        if plain(path, false)? {
            fs::remove_file(path)?;
        }
        Ok(())
    };
    for name in USER_FILES {
        result = remove(&home.join(name)).and(result);
    }
    let logs = home.join("logs");
    if plain(&logs, true)? {
        for entry in fs::read_dir(&logs)? {
            let entry = entry?;
            if entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_prefix("tsf-")?.strip_suffix(".log"))
                .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()))
            {
                result = remove(&entry.path()).and(result);
            }
        }
        let _ = fs::remove_dir(&logs);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let root = std::env::var_os("CARGO_TARGET_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join(format!("fusion-setup-test-{}", nonce()));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn rolls_back_live_files_if_promotion_fails() {
        let root = Scratch::new();
        prepare(&root.0).unwrap();
        let original = root.0.join("fusion_tsf.dll");
        fs::write(&original, b"old").unwrap();
        let stage = Stage::new(&root.0).unwrap();
        fs::write(stage.path().join("fusion_tsf.dll"), b"new").unwrap();
        assert!(Changes::apply(&root.0, Some(&stage)).is_err());
        assert_eq!(fs::read(&original).unwrap(), b"old");
        assert!(!fs::read_dir(&root.0).unwrap().any(|item| {
            item.unwrap()
                .file_name()
                .to_string_lossy()
                .contains(OLD_SUFFIX)
        }));
    }

    #[test]
    fn user_cleanup_is_limited_to_owned_paths() {
        let root = Scratch::new();
        for dir in ["dict", "target", "work", "logs", "chosen-sync-folder"] {
            fs::create_dir(root.0.join(dir)).unwrap();
            fs::write(root.0.join(dir).join("keep"), b"keep").unwrap();
        }
        for name in USER_FILES.iter().copied().chain(["logs/tsf-123.log"]) {
            fs::write(root.0.join(name), b"remove").unwrap();
        }
        remove_user_data(&root.0).unwrap();
        for name in USER_FILES.iter().copied().chain(["logs/tsf-123.log"]) {
            assert!(!root.0.join(name).exists());
        }
        for dir in ["dict", "target", "work", "logs", "chosen-sync-folder"] {
            assert_eq!(fs::read(root.0.join(dir).join("keep")).unwrap(), b"keep");
        }
    }
}
