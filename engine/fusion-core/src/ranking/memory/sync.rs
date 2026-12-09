use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, Metadata},
    hash::{BuildHasher, RandomState},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::dictionary::format::crc32;

use super::{
    Memory, RankingMemory, Row, Selections, store,
    sync_model::{DeviceData, MAX_AGE, Overlay, validate_rows},
    unix_seconds,
};

const HEADER: &[u8] = b"FUSION-IME-SYNC\t1\n";
const EXTENSION: &str = ".sync";
const MAX_DEVICES: usize = 50;
const INTERVAL: Duration = Duration::from_secs(300);

#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncErrorCode {
    #[default]
    None = 0,
    MemoryFileRequired = 1,
    Unavailable = 2,
    PermissionDenied = 3,
    Placeholder = 4,
    InvalidSnapshot = 5,
    LimitExceeded = 6,
    Busy = 7,
    Io = 8,
}

impl From<&io::Error> for SyncErrorCode {
    fn from(error: &io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => Self::Unavailable,
            io::ErrorKind::PermissionDenied => Self::PermissionDenied,
            io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => Self::InvalidSnapshot,
            io::ErrorKind::FileTooLarge => Self::LimitExceeded,
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Self::Busy,
            io::ErrorKind::NotConnected => Self::Placeholder,
            _ => Self::Io,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncStatus {
    pub enabled: bool,
    pub publishing_paused: bool,
    pub last_success_unix_ms: u64,
    /// Number of other devices with valid, recent snapshots.
    pub devices: u32,
    pub last_error: SyncErrorCode,
}

pub(super) struct Link {
    root: Arc<Path>,
    folder: Arc<Mutex<Folder>>,
    pub(super) overlay: Option<Box<Overlay>>,
    status: SyncStatus,
}

impl Link {
    pub(super) fn enabled(&self) -> bool {
        self.status.enabled
    }

    fn matches(&self, link: &Arc<Mutex<Folder>>) -> bool {
        self.enabled() && Arc::ptr_eq(&self.folder, link)
    }

    fn new(root: Arc<Path>, enabled: bool) -> Box<Self> {
        Box::new(Self {
            folder: Arc::new(Mutex::new(Folder {
                root: root.clone(),
                last_attempt: None,
                peers: BTreeMap::new(),
            })),
            root,
            overlay: None,
            status: SyncStatus {
                enabled,
                ..SyncStatus::default()
            },
        })
    }
}

impl Memory {
    fn can_publish(&self, link: &Arc<Mutex<Folder>>, access: &store::SyncAccess) -> bool {
        !self.incognito
            && self
                .sync
                .as_ref()
                .is_some_and(|active| active.matches(link))
            && self
                .store
                .as_ref()
                .is_some_and(|store| store.sync_access() == *access)
    }
}

struct Publication<'a> {
    access: &'a store::SyncAccess,
    directory: &'a Path,
    revision: store::SyncRevision,
    candidate: &'a Identity,
}

struct Folder {
    root: Arc<Path>,
    last_attempt: Option<Instant>,
    peers: BTreeMap<String, Peer>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: SystemTime,
    length: u64,
}

impl Stamp {
    fn read(metadata: &Metadata) -> io::Result<Self> {
        Ok(Self {
            modified: metadata.modified()?,
            length: metadata.len(),
        })
    }

    fn recent(self, now: f64) -> bool {
        now - self
            .modified
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f64()
            <= MAX_AGE
    }
}

#[derive(Default)]
struct Peer {
    checked: Option<Stamp>,
    error: SyncErrorCode,
    good: Option<(Stamp, Arc<DeviceData>)>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Identity {
    id: String,
    version: u64,
    paused: bool,
}

impl Identity {
    fn read(path: &Path) -> io::Result<Option<Self>> {
        let mut bytes = Vec::new();
        match File::open(path) {
            Ok(file) => file.take(512).read_to_end(&mut bytes)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let state: Self = serde_json::from_slice(&bytes)?;
        if !valid_id(&state.id) {
            return Err(store::invalid("invalid sync device identity"));
        }
        Ok(Some(state))
    }

    fn new() -> io::Result<Self> {
        // RandomState draws its keys from the standard library's system-seeded
        // thread-local generator. Use independent threads for the two halves.
        let high = std::thread::Builder::new()
            .spawn(|| RandomState::new().hash_one(0_u8))?
            .join()
            .map_err(|_| io::Error::other("device random generator failed"))?;
        let low = RandomState::new().hash_one(1_u8);
        Ok(Self {
            id: format!("{high:016x}{low:016x}"),
            version: 0,
            paused: false,
        })
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        store::replace_file(path, &store::suffixed(path, ".tmp"), |file| {
            serde_json::to_writer(file, self)?;
            Ok(())
        })
    }
}

fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn device_name(name: &str) -> Option<(&str, bool)> {
    if let Some(id) = name.strip_suffix(EXTENSION).filter(|id| valid_id(id)) {
        return Some((id, false));
    }
    name.strip_prefix('.')
        .and_then(|name| name.strip_suffix(".sync.icloud"))
        .filter(|id| valid_id(id))
        .map(|id| (id, true))
}

fn placeholder(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const OFFLINE: u32 = 0x1000;
        const RECALL_ON_OPEN: u32 = 0x40000;
        const RECALL_ON_DATA_ACCESS: u32 = 0x400000;
        metadata.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = metadata;
        false
    }
}

fn check_metadata(metadata: &Metadata) -> Result<(), SyncErrorCode> {
    if placeholder(metadata) {
        return Err(SyncErrorCode::Placeholder);
    }
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(SyncErrorCode::InvalidSnapshot);
    }
    if metadata.len() > store::MAX_FILE_BYTES {
        return Err(SyncErrorCode::LimitExceeded);
    }
    Ok(())
}

fn check_target(path: &Path) -> io::Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let sibling = path.with_file_name(format!(
                ".{}.icloud",
                path.file_name().unwrap().to_string_lossy(),
            ));
            return match fs::symlink_metadata(sibling) {
                Ok(_) => Err(io::ErrorKind::NotConnected.into()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error),
            };
        }
        Err(error) => return Err(error),
    };
    if placeholder(&metadata) {
        return Err(io::ErrorKind::NotConnected.into());
    }
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(store::invalid("invalid device file type"));
    }
    Ok(())
}

impl Folder {
    fn directory(&self) -> Result<PathBuf, SyncErrorCode> {
        let root = fs::metadata(&self.root).map_err(|error| SyncErrorCode::from(&error))?;
        if placeholder(&root) {
            return Err(SyncErrorCode::Placeholder);
        }
        if !root.is_dir() {
            return Err(SyncErrorCode::Unavailable);
        }
        let parent = self.root.join("fusion-ime-sync");
        let directory = parent.join("devices");
        for path in [&parent, &directory] {
            match fs::metadata(path) {
                Ok(metadata) if placeholder(&metadata) => return Err(SyncErrorCode::Placeholder),
                Ok(metadata) if !metadata.is_dir() => return Err(SyncErrorCode::Unavailable),
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => break,
                Err(error) => return Err(SyncErrorCode::from(&error)),
            }
        }
        Ok(directory)
    }

    fn scan(&mut self, directory: &Path, own: Option<&str>, now: f64) -> SyncErrorCode {
        let read = match fs::read_dir(directory) {
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return if self.peers.is_empty() {
                    SyncErrorCode::None
                } else {
                    SyncErrorCode::Unavailable
                };
            }
            Err(error) => return SyncErrorCode::from(&error),
        };
        let mut candidates = BTreeMap::new();
        let mut error = SyncErrorCode::None;
        for entry in read {
            let entry = match entry {
                Ok(entry) => entry,
                Err(issue) => return SyncErrorCode::from(&issue),
            };
            let name = entry.file_name();
            let Some((id, is_placeholder)) = name.to_str().and_then(device_name) else {
                continue;
            };
            if Some(id) == own {
                continue;
            }
            let metadata = entry.metadata();
            let stamp = metadata
                .as_ref()
                .ok()
                .and_then(|metadata| Stamp::read(metadata).ok());
            if stamp.is_some_and(|stamp| !stamp.recent(now)) {
                continue;
            }
            let metadata_error = if is_placeholder {
                SyncErrorCode::Placeholder
            } else {
                match &metadata {
                    Ok(_) if stamp.is_none() => SyncErrorCode::Io,
                    Ok(metadata) => check_metadata(metadata).err().unwrap_or_default(),
                    Err(issue) => SyncErrorCode::from(issue),
                }
            };
            let candidate = (id.to_owned(), entry.path(), stamp, metadata_error);
            if is_placeholder {
                candidates.entry(id.to_owned()).or_insert(candidate);
            } else {
                candidates.insert(id.to_owned(), candidate);
            }
        }
        let mut candidates: Vec<_> = candidates.into_values().collect();
        candidates.sort_unstable_by(|(a, _, a_stamp, _), (b, _, b_stamp, _)| {
            b_stamp
                .map(|stamp| stamp.modified)
                .cmp(&a_stamp.map(|stamp| stamp.modified))
                .then_with(|| a.cmp(b))
        });
        candidates.truncate(MAX_DEVICES);
        let retained: BTreeSet<_> = candidates.iter().map(|(id, ..)| id.as_str()).collect();
        self.peers.retain(|id, peer| {
            retained.contains(id.as_str())
                && peer
                    .good
                    .as_ref()
                    .is_none_or(|(stamp, _)| stamp.recent(now))
        });
        for (id, path, stamp, metadata_error) in candidates {
            let peer = self.peers.entry(id.clone()).or_default();
            if metadata_error != SyncErrorCode::None {
                peer.error = metadata_error;
                // Reconsider the path when the provider hydrates the file.
                peer.checked = None;
            } else if peer.checked != stamp {
                let stamp = stamp.expect("successful metadata read includes a stamp");
                peer.error = match read_snapshot(&path, &id, stamp) {
                    Ok(snapshot) => {
                        let mut accepted_stamp = stamp;
                        if let Some((prev_stamp, previous)) = &mut peer.good {
                            accepted_stamp.modified = stamp.modified.max(prev_stamp.modified);
                            if previous.version >= snapshot.version {
                                *prev_stamp = accepted_stamp;
                            } else {
                                peer.good = Some((accepted_stamp, Arc::new(snapshot)));
                            }
                        } else {
                            peer.good = Some((stamp, Arc::new(snapshot)));
                        }
                        SyncErrorCode::None
                    }
                    Err(error) => error,
                };
                peer.checked = matches!(
                    peer.error,
                    SyncErrorCode::None
                        | SyncErrorCode::InvalidSnapshot
                        | SyncErrorCode::LimitExceeded
                )
                .then_some(stamp);
            }
            if error == SyncErrorCode::None {
                error = peer.error;
            }
        }
        error
    }
}

fn encode(snapshot: &DeviceData) -> io::Result<Vec<u8>> {
    let payload = serde_json::to_vec(snapshot)?;
    let mut bytes = HEADER.to_vec();
    bytes.extend(format!("{:08x}\t", crc32(&payload)).bytes());
    bytes.extend(payload);
    bytes.push(b'\n');
    if bytes.len() as u64 > store::MAX_FILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            "sync snapshot is full",
        ));
    }
    Ok(bytes)
}

fn decode(bytes: &[u8], id: &str) -> io::Result<DeviceData> {
    let (checksum, payload) = bytes
        .strip_prefix(HEADER)
        .and_then(|bytes| bytes.split_first_chunk::<8>())
        .and_then(|(checksum, rest)| {
            rest.strip_prefix(b"\t")
                .and_then(|rest| rest.strip_suffix(b"\n"))
                .map(|payload| (checksum, payload))
        })
        .ok_or_else(|| store::invalid("invalid sync header"))?;
    let expected = std::str::from_utf8(checksum)
        .ok()
        .and_then(|hex| u32::from_str_radix(hex, 16).ok());
    if expected != Some(crc32(payload)) {
        return Err(store::invalid("sync checksum mismatch"));
    }
    let snapshot: DeviceData =
        serde_json::from_slice(payload).map_err(|_| store::invalid("invalid sync payload"))?;
    if snapshot.id != id || snapshot.version == 0 || !snapshot.deletions.valid() {
        return Err(store::invalid("invalid sync snapshot"));
    }
    validate_rows(&snapshot.rows)?;
    Ok(snapshot)
}

fn read_snapshot(path: &Path, id: &str, stamp: Stamp) -> Result<DeviceData, SyncErrorCode> {
    let file = File::open(path).map_err(|error| SyncErrorCode::from(&error))?;
    let metadata = file
        .metadata()
        .map_err(|error| SyncErrorCode::from(&error))?;
    check_metadata(&metadata)?;
    if Stamp::read(&metadata).ok() != Some(stamp) {
        return Err(SyncErrorCode::Busy);
    }
    let mut bytes = Vec::with_capacity(stamp.length as usize);
    file.take(store::MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| SyncErrorCode::from(&error))?;
    if bytes.len() as u64 > store::MAX_FILE_BYTES {
        return Err(SyncErrorCode::LimitExceeded);
    }
    decode(&bytes, id).map_err(|error| SyncErrorCode::from(&error))
}

fn create_directory(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
        Err(error) => Err(error),
    }
}

impl RankingMemory {
    /// Configure a cloud-synced directory and attempt the first reconciliation.
    pub fn set_sync_folder(&self, path: Option<&Path>) -> SyncStatus {
        let path = path.map(std::path::absolute).transpose();
        match path {
            Ok(path) => {
                self.change(|memory| {
                    if let Some(root) = path {
                        memory.sync = Some(Link::new(Arc::from(root), true));
                    } else if let Some(active) = &memory.sync {
                        memory.sync = Some(Link::new(active.root.clone(), false));
                    }
                    memory.invalidate_content();
                });
                self.run_sync(true, true)
            }
            Err(error) => self.change(|memory| {
                let status = SyncStatus {
                    last_error: SyncErrorCode::from(&error),
                    ..memory
                        .sync
                        .as_ref()
                        .map_or_else(SyncStatus::default, |link| link.status)
                };
                if let Some(active) = &mut memory.sync {
                    active.status = status;
                }
                status
            }),
        }
    }

    pub fn sync_now(&self) -> SyncStatus {
        self.run_sync(true, false)
    }

    pub fn sync_status(&self) -> SyncStatus {
        self.0
            .read()
            .expect("ranking memory lock")
            .sync
            .as_ref()
            .map_or_else(SyncStatus::default, |link| link.status)
    }

    fn sync_link(&self, only_enabled: bool) -> Option<Arc<Mutex<Folder>>> {
        self.0
            .read()
            .expect("ranking memory lock")
            .sync
            .as_ref()
            .filter(|active| !only_enabled || active.enabled())
            .map(|link| link.folder.clone())
    }

    pub(super) fn sync_if_due(&self) {
        self.run_sync(false, false);
    }

    fn run_sync(&self, force: bool, resume: bool) -> SyncStatus {
        let Some(link) = self.sync_link(true) else {
            return SyncStatus::default();
        };
        let Ok(mut folder) = link.try_lock() else {
            let mut status = self.sync_status();
            if force {
                status.last_error = SyncErrorCode::Busy;
            }
            return status;
        };
        if !force
            && folder
                .last_attempt
                .is_some_and(|at| at.elapsed() < INTERVAL)
        {
            return self.sync_status();
        }
        folder.last_attempt = Some(Instant::now());
        let result = self.reconcile(&link, &mut folder, resume);
        self.change(|memory| {
            if let Some(active) = &mut memory.sync
                && active.matches(&link)
            {
                match result {
                    Ok((devices, paused, error)) => {
                        active.status.devices = devices as u32;
                        active.status.publishing_paused = paused;
                        active.status.last_error = error;
                        if error == SyncErrorCode::None {
                            active.status.last_success_unix_ms = (unix_seconds() * 1000.0) as u64;
                        }
                    }
                    Err(error) => active.status.last_error = error,
                }
                active.status
            } else {
                SyncStatus::default()
            }
        })
    }

    fn reconcile(
        &self,
        link: &Arc<Mutex<Folder>>,
        folder: &mut Folder,
        resume: bool,
    ) -> Result<(usize, bool, SyncErrorCode), SyncErrorCode> {
        let (access, device) = self.change(|memory| {
            if !memory
                .sync
                .as_ref()
                .is_some_and(|active| active.matches(link))
            {
                return Err(SyncErrorCode::Busy);
            }
            let Some(store) = &memory.store else {
                return Err(SyncErrorCode::MemoryFileRequired);
            };
            let access = store.sync_access();
            memory
                .reload()
                .map_err(|error| SyncErrorCode::from(&error))?;
            if !memory.incognito && memory.selections.deletions.is_none() {
                memory
                    .edit_store(|selections| {
                        selections.deletions = Some(Box::default());
                        Ok(true)
                    })
                    .map_err(|error| SyncErrorCode::from(&error))?;
            }
            let device = if memory.incognito {
                Identity::read(&access.identity).map_err(|error| SyncErrorCode::from(&error))?
            } else {
                let _lease = access
                    .try_lock()
                    .map_err(|error| SyncErrorCode::from(&error))?;
                let result = Identity::read(&access.identity)
                    .map_err(|error| SyncErrorCode::from(&error))?;
                match result {
                    Some(mut device) if resume && device.paused => {
                        device.paused = false;
                        device
                            .save(&access.identity)
                            .map_err(|error| SyncErrorCode::from(&error))?;
                        Some(device)
                    }
                    Some(device) => Some(device),
                    None => {
                        let device =
                            Identity::new().map_err(|error| SyncErrorCode::from(&error))?;
                        device
                            .save(&access.identity)
                            .map_err(|error| SyncErrorCode::from(&error))?;
                        Some(device)
                    }
                }
            };
            Ok((access, device))
        })?;
        let directory = folder.directory()?;
        let now = unix_seconds();
        let id = device.as_ref().map(|device| device.id.as_str());
        let read_error = folder.scan(&directory, id, now);
        let origins: Vec<_> = folder
            .peers
            .values()
            .filter_map(|peer| {
                let (stamp, snapshot) = peer.good.as_ref()?;
                stamp.recent(now).then(|| snapshot.clone())
            })
            .collect();
        let devices = origins.len();

        // The directory and all peer reads occur outside the ranking lock.
        let mut overlay = Overlay::new(origins, id.map(str::to_owned), now);
        let (local, revision, publish, write_error) = self.change(|memory| {
            if !memory
                .sync
                .as_ref()
                .is_some_and(|active| active.matches(link))
            {
                return Err(SyncErrorCode::Busy);
            }
            let mut write_error = SyncErrorCode::None;
            if !memory.incognito
                && memory.retry.is_none()
                && overlay.has_cuts(&memory.selections)
                && let Err(error) = memory.edit_store(|local| Ok(overlay.prune_local(local)))
            {
                write_error = SyncErrorCode::from(&error);
            }
            let publish = memory
                .store
                .as_ref()
                .filter(|store| {
                    store.sync_access() == access
                        && !memory.incognito
                        && memory.retry.is_none()
                        && write_error == SyncErrorCode::None
                        && device.as_ref().is_some_and(|device| !device.paused)
                })
                .map(store::Store::sync_revision);
            let local = memory
                .fallback
                .as_ref()
                .unwrap_or(&memory.selections)
                .clone();
            Ok((local, memory.content_revision, publish, write_error))
        })?;
        overlay.rebuild(&local);
        self.change(|memory| {
            if memory.content_revision != revision
                || !memory
                    .sync
                    .as_ref()
                    .is_some_and(|active| active.matches(link))
            {
                return Err(SyncErrorCode::Busy);
            }
            let active = memory.sync.as_mut().unwrap();
            let changed = active
                .overlay
                .as_ref()
                .is_none_or(|old| old.effective != overlay.effective);
            active.overlay = Some(Box::new(overlay));
            if changed {
                memory.invalidate_content();
            }
            Ok(())
        })?;
        let mut error = read_error;
        let mut paused = device.as_ref().is_some_and(|device| device.paused);
        if write_error != SyncErrorCode::None {
            error = write_error;
        }
        if let (Some(revision), Some(device)) = (publish, device) {
            let publication = Publication {
                access: &access,
                directory: &directory,
                revision,
                candidate: &device,
            };
            match self.publish(link, publication, local, now) {
                Ok(stopped) => paused = stopped,
                Err(issue) => error = SyncErrorCode::from(&issue),
            }
        }
        Ok((devices, paused, error))
    }

    fn publish(
        &self,
        link: &Arc<Mutex<Folder>>,
        publication: Publication<'_>,
        local: Selections,
        now: f64,
    ) -> io::Result<bool> {
        let Publication {
            access,
            directory,
            revision,
            candidate,
        } = publication;
        let device = {
            let memory = self.0.read().expect("ranking memory lock");
            if !memory.can_publish(link, access) {
                return Ok(false);
            }
            let _lease = access.try_lock()?;
            access.check_revision(revision)?;
            let mut identity = Identity::read(&access.identity)?
                .ok_or_else(|| store::invalid("missing sync identity"))?;
            if identity.paused {
                return Ok(true);
            }
            // A different process may have published a newer local journal view.
            if identity.version != candidate.version || identity.id != candidate.id {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "device snapshot advanced",
                ));
            }
            identity.version = identity
                .version
                .checked_add(1)
                .ok_or_else(|| store::invalid("sync version overflow"))?;
            identity.save(&access.identity)?;
            identity
        };
        let mut deletions = local.deletions.as_deref().cloned().unwrap_or_default();
        deletions.expire(now);
        let snapshot = DeviceData {
            id: device.id.clone(),
            version: device.version,
            deletions,
            rows: local
                .rows()
                .filter(|row| now - row.timestamp() <= MAX_AGE)
                .collect::<Vec<Row>>(),
        };
        let bytes = encode(&snapshot)?;
        if !self
            .0
            .read()
            .expect("ranking memory lock")
            .can_publish(link, access)
        {
            return Ok(false);
        }
        let target = directory.join(format!("{}{EXTENSION}", device.id));
        check_target(&target)?;
        let staging = directory.join(format!(".{}-{}.tmp", device.id, device.version));
        create_directory(directory.parent().expect("sync directory parent"))?;
        create_directory(directory)?;
        let mut output = File::create_new(&staging)?;
        let result = (|| {
            output.write_all(&bytes)?;
            output.sync_all()?;
            drop(output);
            let memory = self.0.read().expect("ranking memory lock");
            if !memory.can_publish(link, access) {
                return Ok(false);
            }
            let _lease = access.try_lock()?;
            let current = Identity::read(&access.identity)?
                .ok_or_else(|| store::invalid("missing sync identity"))?;
            if current.paused {
                return Ok(true);
            }
            if current.version != device.version || current.id != device.id {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "device snapshot advanced",
                ));
            }
            check_target(&target)?;
            fs::rename(&staging, &target)?;
            Ok(false)
        })();
        let _ = fs::remove_file(&staging);
        result
    }

    /// Pause publishing for this local journal and remove its canonical snapshot.
    /// A later explicit folder configuration resumes publishing.
    pub fn delete_sync_file(&self) -> io::Result<()> {
        let Some(link) = self.sync_link(false) else {
            return Ok(());
        };
        let folder = link.lock().expect("sync folder lock");
        let mut paused = false;
        let result = (|| {
            let memory = self.0.read().expect("ranking memory lock");
            memory.allow_writes()?;
            let store = memory
                .store
                .as_ref()
                .ok_or_else(|| io::Error::other("attach the memory file first"))?;
            let access = store.sync_access();
            let _lease = access.try_lock()?;
            if let Some(mut device) = Identity::read(&access.identity)? {
                device.paused = true;
                device.save(&access.identity)?;
                paused = true;
                let directory = folder.directory().map_err(|code| match code {
                    SyncErrorCode::Unavailable => {
                        io::Error::new(io::ErrorKind::NotFound, "sync folder unavailable")
                    }
                    SyncErrorCode::PermissionDenied => io::ErrorKind::PermissionDenied.into(),
                    SyncErrorCode::Placeholder => io::ErrorKind::NotConnected.into(),
                    _ => io::Error::other("sync folder unavailable"),
                })?;
                let path = directory.join(format!("{}{EXTENSION}", device.id));
                check_target(&path)?;
                match fs::remove_file(path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
            }
            Ok(())
        })();
        self.change(|memory| {
            if let Some(active) = &mut memory.sync
                && Arc::ptr_eq(&active.folder, &link)
            {
                active.status.last_error = result
                    .as_ref()
                    .err()
                    .map_or(SyncErrorCode::None, SyncErrorCode::from);
                active.status.publishing_paused |= paused;
            }
        });
        result
    }
}

#[cfg(test)]
mod tests;
