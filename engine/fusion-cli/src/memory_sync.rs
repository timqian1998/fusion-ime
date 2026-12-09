use std::{ffi::OsString, path::PathBuf};

use fusion_core::{Engine, Settings, ranking::SyncErrorCode};

pub(super) fn run(mut args: impl Iterator<Item = OsString>) -> Result<(), String> {
    let mut memory_file = None;
    let mut sync_folder = None;
    while let Some(flag) = args.next() {
        let slot = match flag.to_str() {
            Some("--memory-file") => &mut memory_file,
            Some("--sync-folder") => &mut sync_folder,
            Some("-h" | "--help") => {
                println!(
                    "Usage: fusion-cli memory-sync --memory-file PATH --sync-folder EXISTING_DIRECTORY"
                );
                return Ok(());
            }
            _ => return Err(format!("unknown argument {}", flag.to_string_lossy())),
        };
        let value = args
            .next()
            .filter(|path| !path.is_empty())
            .ok_or_else(|| format!("missing path for {}", flag.to_string_lossy()))?;
        if slot.replace(PathBuf::from(value)).is_some() {
            return Err(format!("duplicate argument {}", flag.to_string_lossy()));
        }
    }
    let memory_file = memory_file.ok_or("missing --memory-file")?;
    let sync_folder = sync_folder.ok_or("missing --sync-folder")?;
    let engine = Engine::new(Settings::default());
    engine
        .set_memory_file(Some(&memory_file))
        .map_err(|error| format!("{}: {error}", memory_file.display()))?;
    let status = engine.set_sync_folder(Some(&sync_folder));
    println!(
        "enabled={} devices={} last_success_unix_ms={} publishing_paused={} error={:?}",
        status.enabled,
        status.devices,
        status.last_success_unix_ms,
        status.publishing_paused,
        status.last_error,
    );
    if status.last_error != SyncErrorCode::None {
        return Err(format!(
            "sync did not complete in {}",
            sync_folder.display()
        ));
    }
    Ok(())
}
