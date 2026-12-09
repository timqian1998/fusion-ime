use std::path::Path;

use fusion_core::ranking::{MemoryIssue, MemoryStatus, RankingMemory, SyncStatus};

use super::{RESULTS, Status, Utf8, guard, output, with_engine};

/// # Safety
/// The caller supplies a writable output slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_maintain_memory(engine: u64, out: *mut u8) -> Status {
    guard(|| unsafe {
        output(out, || {
            let memory = with_engine(engine, |state| Ok(state.engine.ranking_memory()))?;
            memory.maintain().map(u8::from).map_err(|_| Status::IoError)
        })
    })
}

#[repr(C)]
#[derive(Default)]
pub struct MemoryIssueView {
    pub code: u32,
    pub line: u32,
    pub message: Utf8,
}

impl From<Option<MemoryIssue>> for MemoryIssueView {
    fn from(issue: Option<MemoryIssue>) -> Self {
        issue.map_or_else(Self::default, |issue| Self {
            code: issue.code as u32,
            line: issue.line,
            message: Utf8::view(issue.message.as_bytes()),
        })
    }
}

#[repr(C)]
pub struct MemoryImportView {
    pub added: u32,
    pub merged: u32,
    pub skipped: u32,
    pub first_issue: MemoryIssueView,
    pub error: MemoryIssueView,
}

#[repr(C)]
pub struct MemoryExportView {
    pub written: u32,
    pub error: MemoryIssueView,
}

#[repr(C)]
pub struct MemoryStatusView {
    pub entries: u64,
    pub unix_milliseconds: u64,
    pub last_error: MemoryIssueView,
    pub consecutive_failures: u32,
    pub file_attached: u8,
    pub incognito: u8,
}

impl From<MemoryStatus> for MemoryStatusView {
    fn from(status: MemoryStatus) -> Self {
        Self {
            entries: status.entries as u64,
            unix_milliseconds: status
                .last_error
                .map_or(0, |failure| failure.unix_milliseconds),
            last_error: status.last_error.map(|failure| failure.issue).into(),
            consecutive_failures: status
                .last_error
                .map_or(0, |failure| failure.consecutive_failures),
            file_attached: u8::from(status.file_attached),
            incognito: u8::from(status.incognito),
        }
    }
}

/// # Safety
/// The path bytes must be readable and `out` must be writable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_import_memory_report(
    engine: u64,
    path: Utf8,
    out: *mut MemoryImportView,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            let path = path.read()?;
            with_engine(engine, |state| {
                let report = state.engine.import_memory_report(Path::new(path));
                Ok(MemoryImportView {
                    added: report.added,
                    merged: report.merged,
                    skipped: report.skipped,
                    first_issue: report.first_issue.into(),
                    error: report.error.into(),
                })
            })
        })
    })
}

/// # Safety
/// The path bytes must be readable and `out` must be writable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_export_memory_report(
    engine: u64,
    path: Utf8,
    out: *mut MemoryExportView,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            let path = path.read()?;
            with_engine(engine, |state| {
                let report = state.engine.export_memory_report(Path::new(path));
                Ok(MemoryExportView {
                    written: report.written,
                    error: report.error.into(),
                })
            })
        })
    })
}

/// # Safety
/// `out` must be writable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_memory_status(
    engine: u64,
    out: *mut MemoryStatusView,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            with_engine(engine, |state| Ok(state.engine.memory_status().into()))
        })
    })
}

/// # Safety
/// `out` must be writable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_retry_memory(
    engine: u64,
    out: *mut MemoryIssueView,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            with_engine(engine, |state| Ok(state.engine.retry_memory().err().into()))
        })
    })
}

/// # Safety
/// The path bytes must be readable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_set_memory_file(engine: u64, path: Utf8) -> Status {
    guard(|| {
        let path = unsafe { path.read()? };
        with_engine(engine, |state| {
            state
                .engine
                .set_memory_file((!path.is_empty()).then(|| Path::new(path)))
                .map_err(|_| Status::IoError)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn fusion_ime_engine_set_incognito(engine: u64, enabled: u8) -> Status {
    guard(|| {
        if enabled > 1 {
            return Err(Status::InvalidArgument);
        }
        with_engine(engine, |state| {
            state.engine.set_incognito(enabled != 0);
            Ok(())
        })
    })
}

/// # Safety
/// The result handle and key bytes must remain valid during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_delete_learning(
    engine: u64,
    result: u64,
    list: u32,
    index: usize,
    keys: Utf8,
) -> Status {
    guard(|| {
        let keys = unsafe { keys.read()? };
        with_engine(engine, |state| {
            let result = RESULTS.get(result)?;
            let result = result.composition()?;
            if result.engine != engine || result.keys != keys {
                return Err(Status::InvalidArgument);
            }
            let candidate = result.candidate(list, index)?;
            let covered = keys
                .get(..candidate.covered_keys)
                .ok_or(Status::InvalidArgument)?;
            state
                .engine
                .delete_learning(covered, candidate)
                .map(|_| ())
                .map_err(|_| Status::IoError)
        })
    })
}

/// # Safety
/// The path bytes must be readable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_export_memory(engine: u64, path: Utf8) -> Status {
    guard(|| {
        let path = unsafe { path.read()? };
        with_engine(engine, |state| {
            state
                .engine
                .export_memory(Path::new(path))
                .map_err(|_| Status::IoError)
        })
    })
}

/// # Safety
/// The path bytes must be readable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_import_memory(engine: u64, path: Utf8) -> Status {
    guard(|| {
        let path = unsafe { path.read()? };
        with_engine(engine, |state| {
            state
                .engine
                .import_memory(Path::new(path))
                .map_err(|_| Status::IoError)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn fusion_ime_engine_clear_memory(engine: u64) -> Status {
    guard(|| {
        with_engine(engine, |state| {
            state.engine.clear_memory().map_err(|_| Status::IoError)
        })
    })
}

#[repr(C)]
pub struct SyncStatusView {
    pub last_success_unix_ms: u64,
    pub devices: u32,
    pub last_error: u32,
    pub enabled: u8,
    pub publishing_paused: u8,
}

impl From<SyncStatus> for SyncStatusView {
    fn from(status: SyncStatus) -> Self {
        Self {
            last_success_unix_ms: status.last_success_unix_ms,
            devices: status.devices,
            last_error: status.last_error as u32,
            enabled: u8::from(status.enabled),
            publishing_paused: u8::from(status.publishing_paused),
        }
    }
}

fn ranking_memory(engine: u64) -> Result<RankingMemory, Status> {
    with_engine(engine, |state| Ok(state.engine.ranking_memory()))
}

/// # Safety
/// The path bytes must be readable and the output slot must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_set_sync_folder(
    engine: u64,
    path: Utf8,
    out: *mut SyncStatusView,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            let path = path.read()?;
            Ok(ranking_memory(engine)?
                .set_sync_folder((!path.is_empty()).then(|| Path::new(path)))
                .into())
        })
    })
}

/// # Safety
/// The output slot must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_sync_now(
    engine: u64,
    out: *mut SyncStatusView,
) -> Status {
    guard(|| unsafe { output(out, || Ok(ranking_memory(engine)?.sync_now().into())) })
}

/// # Safety
/// The output slot must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_sync_status(
    engine: u64,
    out: *mut SyncStatusView,
) -> Status {
    guard(|| unsafe { output(out, || Ok(ranking_memory(engine)?.sync_status().into())) })
}

#[unsafe(no_mangle)]
pub extern "C" fn fusion_ime_engine_delete_sync_file(engine: u64) -> Status {
    guard(|| {
        ranking_memory(engine)?
            .delete_sync_file()
            .map_err(|_| Status::IoError)
    })
}
