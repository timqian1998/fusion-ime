use std::{
    collections::HashMap,
    ffi::OsString,
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, BufRead, BufReader, BufWriter, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex, Weak,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use serde::{Deserialize, Serialize};

use crate::dictionary::format::crc32;

use super::{Batch, Row, Selections, Tombstones};

const HEADER: &str = "FUSION-IME-MEMORY\t1\t";
const HEADER_LEN: usize = HEADER.len() + 17;
pub(super) const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
pub(super) const MAX_JOURNAL_BYTES: u64 = 256 * 1024;
pub(crate) const CHECK_INTERVAL: Duration = Duration::from_millis(100);
// Appends hold the writer lock for microseconds; only a compaction syncs to disk
// (F_FULLFSYNC on macOS can take several milliseconds when the disk is busy).
const LOCK_TIMEOUT: Duration = Duration::from_millis(200);

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Frame<T = Vec<Row>> {
    Restore(Row),
    Learn { at: f64, rows: T },
    Sync(Tombstones),
}

pub(super) struct Store {
    path: PathBuf,
    lock: PathBuf,
    staging: PathBuf,
    last_checked: Instant,
    notifications: Arc<AtomicU64>,
    seen_notification: u64,
    stamp: Option<Stamp>,
    generation: u64,
    valid_end: u64,
    journal_start: u64,
    uncertain_append: Option<(u64, u64, Vec<u8>)>,
    reader_blocked_since: Option<Instant>,
    #[cfg(test)]
    pub(super) refresh_io: (usize, usize),
}

pub(super) struct Compaction {
    path: PathBuf,
    staging: PathBuf,
    generation: u64,
    stamp: Stamp,
    length: u64,
    _lease: File,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct SyncAccess {
    lock: PathBuf,
    journal: PathBuf,
    pub(super) identity: PathBuf,
}

#[derive(Clone, Copy)]
pub(super) struct SyncRevision {
    stamp: Option<Stamp>,
    generation: u64,
}

impl SyncAccess {
    pub(super) fn try_lock(&self) -> io::Result<File> {
        let lock = open_lock(&self.lock)?;
        if !try_exclusive(&lock)? {
            return Err(lock_timeout());
        }
        Ok(lock)
    }

    pub(super) fn check_revision(&self, expected: SyncRevision) -> io::Result<()> {
        let current = match File::open(&self.journal) {
            Ok(mut file) => {
                let stamp = Stamp::read(file.metadata()?)?;
                Some((stamp, read_header(&mut file)?))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        if current == expected.stamp.map(|stamp| (stamp, expected.generation)) {
            Ok(())
        } else {
            Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "local journal changed during sync",
            ))
        }
    }
}

impl Drop for Compaction {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.staging);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: SystemTime,
    length: u64,
}

impl Stamp {
    fn read(metadata: fs::Metadata) -> io::Result<Self> {
        Ok(Self {
            modified: metadata.modified()?,
            length: metadata.len(),
        })
    }
}

fn journal_notifications(path: &Path) -> Arc<AtomicU64> {
    static JOURNALS: LazyLock<Mutex<HashMap<PathBuf, Weak<AtomicU64>>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    let mut journals = JOURNALS.lock().expect("journal notification lock");
    journals.retain(|_, notification| notification.strong_count() != 0);
    if let Some(notification) = journals.get(path).and_then(Weak::upgrade) {
        return notification;
    }
    let notification = Arc::new(AtomicU64::new(0));
    journals.insert(path.to_owned(), Arc::downgrade(&notification));
    notification
}

impl Store {
    pub(super) fn new(path: &Path) -> io::Result<Self> {
        let path = std::path::absolute(path)?;
        if path.file_name().is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "missing memory file name",
            ));
        }
        let notifications = journal_notifications(&path);
        Ok(Self {
            lock: suffixed(&path, ".lock"),
            staging: suffixed(&path, ".tmp"),
            path,
            last_checked: Instant::now(),
            seen_notification: notifications.load(Ordering::Acquire),
            notifications,
            stamp: None,
            generation: 0,
            valid_end: 0,
            journal_start: 0,
            uncertain_append: None,
            reader_blocked_since: None,
            #[cfg(test)]
            refresh_io: (0, 0),
        })
    }

    pub(super) fn same_file(&self, other: &Self) -> bool {
        self.path == other.path
    }

    pub(super) fn sync_access(&self) -> SyncAccess {
        SyncAccess {
            lock: self.lock.clone(),
            journal: self.path.clone(),
            identity: suffixed(&self.path, ".sync-id"),
        }
    }

    pub(super) fn sync_revision(&self) -> SyncRevision {
        SyncRevision {
            stamp: self.stamp,
            generation: self.generation,
        }
    }

    pub(super) fn check_external_path(&self, path: &Path) -> io::Result<()> {
        let path = comparable_path(path)?;
        for reserved in [
            self.path.clone(),
            self.lock.clone(),
            self.staging.clone(),
            suffixed(&self.path, ".compact.lock"),
            suffixed(&self.path, ".compact.tmp"),
            suffixed(&self.path, ".sync-id"),
            suffixed(&self.path, ".sync-id.tmp"),
        ] {
            let reserved = comparable_path(&reserved)?;
            if path == reserved || path.as_os_str().eq_ignore_ascii_case(reserved.as_os_str()) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "memory journal path is reserved",
                ));
            }
        }
        Ok(())
    }

    pub(super) fn refresh_due(&self) -> bool {
        self.notified() || self.last_checked.elapsed() >= CHECK_INTERVAL
    }

    fn notified(&self) -> bool {
        self.notifications.load(Ordering::Acquire) != self.seen_notification
    }

    fn notify_peers(&mut self) {
        self.seen_notification = self
            .notifications
            .fetch_add(1, Ordering::Release)
            .wrapping_add(1);
    }

    pub(super) fn refresh(&mut self, selections: &mut Selections) -> io::Result<bool> {
        // Poll both missing and populated journals on the same schedule.
        // Same-process engines can observe a published write on the next query.
        let notified = self.notified();
        if !notified && self.last_checked.elapsed() < CHECK_INTERVAL {
            return Ok(false);
        }
        self.last_checked = Instant::now();
        if !notified {
            #[cfg(test)]
            {
                self.refresh_io.0 += 1;
            }
            let stamp = match fs::metadata(&self.path) {
                Ok(metadata) => Some(Stamp::read(metadata)?),
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => return Err(error),
            };
            if stamp == self.stamp {
                self.reader_blocked_since = None;
                return Ok(false);
            }
        }
        let lock = self.reader_lock()?;
        if let Some(lock) = &lock {
            match lock.try_lock_shared() {
                Ok(()) => {}
                Err(TryLockError::WouldBlock) => {
                    let since = self.reader_blocked_since.get_or_insert_with(Instant::now);
                    return if since.elapsed() >= LOCK_TIMEOUT {
                        Err(lock_timeout())
                    } else {
                        Ok(false)
                    };
                }
                Err(TryLockError::Error(error)) => return Err(error),
            }
        }
        self.reader_blocked_since = None;
        #[cfg(test)]
        {
            self.refresh_io.1 += 1;
        }
        self.update(selections)
    }

    pub(super) fn reload(&mut self, selections: &mut Selections) -> io::Result<bool> {
        let lock = self.reader_lock()?;
        if let Some(lock) = &lock {
            take_lock(|| lock.try_lock_shared())?;
        }
        self.reader_blocked_since = None;
        self.update(selections)
    }

    fn reader_lock(&self) -> io::Result<Option<File>> {
        match File::open(&self.lock) {
            Ok(file) => Ok(Some(file)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn writer_lock(&self) -> io::Result<File> {
        fs::create_dir_all(
            self.path
                .parent()
                .expect("absolute journal path has a parent"),
        )?;
        let lock = open_lock(&self.lock)?;
        take_lock(|| lock.try_lock())?;
        Ok(lock)
    }

    pub(super) fn needs_compaction(&self) -> bool {
        self.valid_end - self.journal_start >= MAX_JOURNAL_BYTES
            || self.valid_end >= 3 * MAX_FILE_BYTES / 4 && self.valid_end > self.journal_start
    }

    pub(super) fn compaction(&self) -> io::Result<Option<Compaction>> {
        if !self.needs_compaction() {
            return Ok(None);
        }
        let Some(stamp) = self.stamp else {
            return Ok(None);
        };
        if Stamp::read(fs::metadata(&self.path)?)? != stamp {
            return Ok(None);
        }
        // Serialize staging writers independently of the journal's reader/writer lock.
        let lease = open_lock(&suffixed(&self.path, ".compact.lock"))?;
        if !try_exclusive(&lease)? {
            return Ok(None);
        }
        Ok(Some(Compaction {
            path: self.path.clone(),
            staging: suffixed(&self.path, ".compact.tmp"),
            generation: self.generation,
            stamp,
            length: 0,
            _lease: lease,
        }))
    }

    pub(super) fn install_compaction(&mut self, job: &Compaction) -> io::Result<bool> {
        if self.path != job.path
            || self.generation != job.generation
            || self.stamp != Some(job.stamp)
        {
            return Ok(false);
        }
        let lock = open_lock(&self.lock)?;
        if !try_exclusive(&lock)? {
            return Ok(false);
        }
        // A peer could append or replace the journal while the snapshot was syncing.
        let mut current = File::open(&self.path)?;
        if Stamp::read(current.metadata()?)? != job.stamp
            || read_header(&mut current)? != job.generation
        {
            return Ok(false);
        }
        drop(current);
        fs::rename(&job.staging, &self.path)?;
        self.replaced(job.length, job.generation.wrapping_add(1));
        Ok(true)
    }

    fn initialize(&mut self, encoded: &[u8]) -> io::Result<()> {
        let generation = self.generation.wrapping_add(1);
        // The first frame has the same durability as an ordinary append. Publishing
        // the header and frame together also avoids an incomplete header on process exit.
        let mut file = create_staging(&self.staging)?;
        let result =
            writeln!(file, "{HEADER}{generation:016x}").and_then(|()| file.write_all(encoded));
        drop(file);
        result.and_then(|()| fs::rename(&self.staging, &self.path))?;
        self.replaced(HEADER_LEN as u64, generation);
        self.valid_end += encoded.len() as u64;
        Ok(())
    }

    fn replaced(&mut self, length: u64, generation: u64) {
        self.generation = generation;
        self.valid_end = length;
        self.journal_start = length;
        self.stamp = fs::metadata(&self.path).and_then(Stamp::read).ok();
        self.notify_peers();
    }

    // All cooperating readers and writers close the data file before releasing the lock.
    fn update(&mut self, selections: &mut Selections) -> io::Result<bool> {
        let notification = self.notifications.load(Ordering::Acquire);
        let result = self.read_journal(selections);
        if result.is_ok() {
            self.seen_notification = notification;
        }
        result
    }

    fn read_journal(&mut self, selections: &mut Selections) -> io::Result<bool> {
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.stamp = None;
                let changed = self.valid_end != 0;
                if changed {
                    *selections = Selections::default();
                }
                self.generation = 0;
                self.valid_end = 0;
                self.journal_start = 0;
                return Ok(changed);
            }
            Err(error) => return Err(error),
        };
        let stamp = Stamp::read(file.metadata()?)?;
        if stamp.length > MAX_FILE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "memory file exceeds size limit",
            ));
        }
        let mut file = BufReader::new(file);
        let generation = read_header(&mut file)?;
        self.last_checked = Instant::now();
        if self.generation == generation
            && self.stamp == Some(stamp)
            && self.valid_end == stamp.length
        {
            return Ok(false);
        }
        let same_generation = self.generation == generation;
        let appended = same_generation
            && self.stamp.is_some_and(|previous| {
                stamp.length > previous.length
                    || self.valid_end < previous.length && stamp.length >= self.valid_end
            });
        let mut loaded = (!appended).then(Selections::default);
        let mut pending = Vec::new();
        let mut end = if appended {
            self.valid_end
        } else {
            HEADER_LEN as u64
        };
        let mut journal_start = if appended { self.journal_start } else { end };
        if appended {
            file.seek(io::SeekFrom::Start(end))?;
        }
        let mut line = Vec::new();
        while file.read_until(b'\n', &mut line)? != 0 {
            match decode(&line) {
                Ok(Frame::Sync(deletions))
                    if !appended && end == HEADER_LEN as u64 && deletions.valid() =>
                {
                    loaded.as_mut().unwrap().deletions = Some(Box::new(deletions));
                    journal_start += line.len() as u64;
                }
                Ok(Frame::Restore(row)) if !appended && journal_start == end && row.valid() => {
                    let at = row.timestamp();
                    loaded.as_mut().unwrap().insert(row, false, true, at);
                    journal_start += line.len() as u64;
                }
                Ok(Frame::Learn { at, rows })
                    if at.is_finite() && at >= 0.0 && rows.iter().all(Row::valid) =>
                {
                    if let Some(loaded) = &mut loaded {
                        for row in rows {
                            loaded.insert(row, true, true, at);
                        }
                    } else {
                        pending.push((at, rows));
                    }
                }
                _ if file.fill_buf()?.is_empty() => break,
                _ => return Err(invalid("invalid memory journal record")),
            }
            end += line.len() as u64;
            line.clear();
        }
        self.stamp = Some(stamp);
        self.generation = generation;
        self.valid_end = end;
        self.journal_start = journal_start;
        if let Some(loaded) = loaded {
            // A changed modification time can cause a re-read of the same
            // journal. Only a new generation or different rows invalidate it.
            if same_generation && *selections == loaded {
                return Ok(false);
            }
            *selections = loaded;
            return Ok(true);
        }
        let changed = !pending.is_empty();
        for (at, rows) in pending {
            for row in rows {
                selections.insert(row, true, true, at);
            }
        }
        Ok(changed)
    }

    pub(super) fn learn(&mut self, selections: &mut Selections, batch: &Batch) -> io::Result<bool> {
        let _lock = self.writer_lock()?;
        let reloaded = self.update(selections)?;
        let frame = Frame::Learn {
            at: batch.at,
            rows: &batch.rows,
        };
        let encoded = encode(&frame)?;
        if self.valid_end == 0 {
            return self.initialize(&encoded).map(|()| reloaded);
        }
        if self.valid_end + encoded.len() as u64 > MAX_FILE_BYTES {
            self.replace(selections)?;
            if self.valid_end + encoded.len() as u64 > MAX_FILE_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::FileTooLarge,
                    "memory journal is full",
                ));
            }
        }
        let mut file = OpenOptions::new().write(true).open(&self.path)?;
        file.seek(io::SeekFrom::Start(self.valid_end))?;
        if self
            .stamp
            .is_some_and(|stamp| stamp.length != self.valid_end)
        {
            file.set_len(self.valid_end)?;
        }
        // No sync per append: a killed process still leaves the bytes in the OS cache, and
        // after a power loss the CRC check drops the incomplete tail. Compactions still sync
        // before the atomic rename.
        if let Err(error) = file.write_all(&encoded) {
            // Roll back a failed append while other readers and writers are still excluded.
            // If the OS won't truncate a fully written frame, remember it for deduplication.
            if file.set_len(self.valid_end).is_err() {
                self.uncertain_append = Some((self.generation, self.valid_end, encoded));
            }
            return Err(error);
        }
        drop(file);
        self.valid_end += encoded.len() as u64;
        self.stamp = fs::metadata(&self.path).and_then(Stamp::read).ok();
        self.notify_peers();
        Ok(reloaded)
    }

    pub(super) fn recover(
        &mut self,
        selections: &mut Selections,
        pending: &[Batch],
    ) -> io::Result<()> {
        let _lock = self.writer_lock()?;
        let already_written = self.has_uncertain_append()?;
        self.update(selections)?;
        let mut recovered = selections.clone();
        for batch in &pending[usize::from(already_written)..] {
            batch.apply(&mut recovered, true);
        }
        self.replace(&recovered)?;
        self.uncertain_append = None;
        *selections = recovered;
        Ok(())
    }

    fn has_uncertain_append(&self) -> io::Result<bool> {
        let Some((generation, offset, encoded)) = &self.uncertain_append else {
            return Ok(false);
        };
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        };
        if file.metadata()?.len() < offset + encoded.len() as u64
            || read_header(&mut file)? != *generation
        {
            return Ok(false);
        }
        file.seek(io::SeekFrom::Start(*offset))?;
        let mut record = vec![0; encoded.len()];
        file.read_exact(&mut record)?;
        Ok(record == *encoded)
    }

    pub(super) fn edit(
        &mut self,
        selections: &mut Selections,
        edit: impl FnOnce(&mut Selections) -> io::Result<bool>,
    ) -> io::Result<bool> {
        let _lock = self.writer_lock()?;
        self.update(selections)?;
        let mut edited = selections.clone();
        if !edit(&mut edited)? {
            return Ok(false);
        }
        self.replace(&edited)?;
        *selections = edited;
        Ok(true)
    }

    fn replace(&mut self, selections: &Selections) -> io::Result<()> {
        let generation = self.generation.wrapping_add(1);
        let mut length = 0;
        replace_file(&self.path, &self.staging, |file| {
            length = snapshot(file, selections, generation)?;
            Ok(())
        })?;
        self.replaced(length, generation);
        Ok(())
    }
}

impl Compaction {
    pub(super) fn stage(&mut self, selections: &Selections) -> io::Result<()> {
        let mut file = create_staging(&self.staging)?;
        self.length = snapshot(&mut file, selections, self.generation.wrapping_add(1))?;
        file.sync_all()
    }
}

fn snapshot(file: &mut File, selections: &Selections, generation: u64) -> io::Result<u64> {
    let mut writer = BufWriter::new(file);
    writeln!(writer, "{HEADER}{generation:016x}")?;
    let mut length = HEADER_LEN as u64;
    if let Some(deletions) = &selections.deletions {
        let encoded = encode(&Frame::<Vec<Row>>::Sync(*deletions.clone()))?;
        writer.write_all(&encoded)?;
        length += encoded.len() as u64;
    }
    for row in selections.rows() {
        let encoded = encode(&Frame::<Vec<Row>>::Restore(row))?;
        length += encoded.len() as u64;
        if length > MAX_FILE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                "memory snapshot is full",
            ));
        }
        writer.write_all(&encoded)?;
    }
    writer.flush()?;
    Ok(length)
}

fn open_lock(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

fn try_exclusive(lock: &File) -> io::Result<bool> {
    match lock.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

fn read_header(file: &mut impl Read) -> io::Result<u64> {
    let mut header = [0; HEADER_LEN];
    file.read_exact(&mut header)?;
    let header =
        std::str::from_utf8(&header).map_err(|_| invalid("invalid memory journal header"))?;
    let generation = header
        .strip_prefix(HEADER)
        .and_then(|header| header.strip_suffix('\n'))
        .and_then(|digits| u64::from_str_radix(digits, 16).ok());
    generation.ok_or_else(|| invalid("unsupported memory journal version"))
}

fn encode<T: Serialize>(frame: &Frame<T>) -> io::Result<Vec<u8>> {
    let payload = serde_json::to_vec(frame)?;
    let mut record = format!("{:08x}\t", crc32(&payload)).into_bytes();
    record.extend(payload);
    record.push(b'\n');
    Ok(record)
}

fn take_lock(try_lock: impl Fn() -> Result<(), TryLockError>) -> io::Result<()> {
    let started = Instant::now();
    loop {
        match try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::Error(error)) => return Err(error),
            Err(TryLockError::WouldBlock) if started.elapsed() >= LOCK_TIMEOUT => {
                return Err(lock_timeout());
            }
            Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(2)),
        }
    }
}

fn lock_timeout() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "memory file lock timed out")
}

fn decode(line: &[u8]) -> io::Result<Frame> {
    let (checksum, rest) = line
        .split_first_chunk::<8>()
        .ok_or_else(|| invalid("incomplete memory frame"))?;
    let payload = rest
        .strip_prefix(b"\t")
        .and_then(|rest| rest.strip_suffix(b"\n"))
        .ok_or_else(|| invalid("incomplete memory frame"))?;
    let expected = std::str::from_utf8(checksum)
        .ok()
        .and_then(|hex| u32::from_str_radix(hex, 16).ok());
    if expected != Some(crc32(payload)) {
        return Err(invalid("memory checksum mismatch"));
    }
    Ok(serde_json::from_slice(payload)?)
}

pub(super) fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(suffix);
    name.into()
}

fn comparable_path(path: &Path) -> io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    let name = path
        .file_name()
        .ok_or_else(|| invalid("missing file name"))?;
    Ok(path.canonicalize().unwrap_or_else(|_| {
        let parent = path.parent().expect("absolute path has a parent");
        parent
            .canonicalize()
            .unwrap_or_else(|_| parent.to_owned())
            .join(name)
    }))
}

pub(super) fn replace_file(
    path: &Path,
    staging: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let mut file = create_staging(staging)?;
    let written = write(&mut file).and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| fs::rename(staging, path));
    if result.is_err() {
        let _ = fs::remove_file(staging);
    }
    result
}

fn create_staging(staging: &Path) -> io::Result<File> {
    if let Err(error) = fs::remove_file(staging)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(staging)
}

pub(super) fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}
