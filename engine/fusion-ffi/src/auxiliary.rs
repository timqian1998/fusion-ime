use std::{path::Path, sync::Arc};

use fusion_core::auxiliary::{ImportError, ImportReport};

use super::{Status, Utf8, guard, output, with_engine};

#[repr(C)]
pub struct AuxImportView {
    pub format: u32,
    pub error: u32,
    pub characters: usize,
    pub ignored: usize,
    pub malformed: usize,
    pub multi_character: usize,
    pub reading_mismatch: usize,
    pub phonetic_rows: usize,
    pub phonetic_matches: usize,
    pub first_line: usize,
    pub first_summary_len: usize,
    pub first_summary: [u8; 320],
}

impl AuxImportView {
    fn new(report: ImportReport, error: Option<ImportError>) -> Self {
        let (line, summary) = report.first_issue.unwrap_or_default();
        let mut first_summary = [0; 320];
        first_summary[..summary.len()].copy_from_slice(summary.as_bytes());
        Self {
            format: report.format as u32,
            error: match error {
                None => 0,
                Some(ImportError::Read(_)) => 1,
                Some(ImportError::Encoding) => 2,
                Some(ImportError::NotXiaohe) => 3,
                Some(ImportError::Write(_)) => 4,
            },
            characters: report.characters,
            ignored: report.skipped.ignored,
            malformed: report.skipped.malformed,
            multi_character: report.skipped.multi_character,
            reading_mismatch: report.skipped.reading_mismatch,
            phonetic_rows: report.phonetic_rows,
            phonetic_matches: report.phonetic_matches,
            first_line: line,
            first_summary_len: summary.len(),
            first_summary,
        }
    }
}

/// # Safety
/// The paths must be readable and the report slot must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_import_aux_report(
    engine: u64,
    source: Utf8,
    destination: Utf8,
    out: *mut AuxImportView,
) -> Status {
    guard(|| unsafe {
        output(out, || {
            let source = Path::new(source.read()?);
            let destination = Path::new(destination.read()?);
            if source.as_os_str().is_empty() || destination.as_os_str().is_empty() {
                return Err(Status::InvalidArgument);
            }
            with_engine(engine, |state| {
                let (report, result) = state.engine.import_xiaohe_auxiliary_with_directory(
                    source,
                    destination,
                    state.directory.as_deref(),
                );
                let error = match result {
                    Ok(table) => {
                        state.engine.set_xiaohe_auxiliary(Some(Arc::new(table)));
                        None
                    }
                    Err(error) => Some(error),
                };
                Ok(AuxImportView::new(report, error))
            })
        })
    })
}

/// # Safety
/// The path must be readable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_load_aux(engine: u64, path: Utf8) -> Status {
    guard(|| {
        let path = unsafe { path.read()? };
        with_engine(engine, |state| {
            if path.is_empty() {
                state.engine.set_xiaohe_auxiliary(None);
                return Ok(());
            }
            state
                .engine
                .load_xiaohe_auxiliary(Path::new(path))
                .map_err(|error| {
                    if error.kind() == std::io::ErrorKind::InvalidData {
                        Status::InvalidDictionary
                    } else {
                        Status::IoError
                    }
                })
        })
    })
}

/// # Safety
/// The source slot must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fusion_ime_engine_aux_source(engine: u64, out: *mut u32) -> Status {
    guard(|| unsafe {
        output(out, || {
            with_engine(engine, |state| Ok(state.engine.auxiliary_source() as u32))
        })
    })
}
