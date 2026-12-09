#![cfg(all(windows, target_arch = "x86_64"))]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

mod desktop;
mod files;
mod payload;
mod system;
mod ui;

use files::{Changes, Stage};
use system::View::{self, X64, X86};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Default)]
struct Options {
    uninstall: bool,
    silent: bool,
    test_root: Option<PathBuf>,
}

impl Options {
    fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self> {
        let mut options = Self::default();
        let mut no_system = false;
        let mut arguments = arguments.into_iter();
        while let Some(flag) = arguments.next() {
            match flag.to_str() {
                Some("--uninstall") => options.uninstall = true,
                Some("--silent") => options.silent = true,
                Some("--no-system") => no_system = true,
                Some("--install-dir") if options.test_root.is_none() => {
                    options.test_root = Some(arguments.next().ok_or(ui::BAD_ARGUMENTS)?.into());
                }
                _ => return Err(ui::BAD_ARGUMENTS.into()),
            }
        }
        if no_system != options.test_root.is_some() {
            return Err(ui::BAD_ARGUMENTS.into());
        }
        Ok(options)
    }
}

fn install(
    executable: &Path,
    root: &Path,
    previous: Option<[Option<PathBuf>; 2]>,
    upgrade: bool,
    retire: &impl Fn(&Path) -> Result<()>,
    progress: &dyn Fn(u32),
) -> Result<()> {
    let result = (|| {
        files::prepare(root)?;
        let stage = Stage::new(root)?;
        let size = payload::extract(executable, stage.path(), &progress)?;
        files::retire_parked(root, retire)?;
        let changes = Changes::apply(root, Some(&stage))?;
        if let Some(previous) = previous {
            system::check_application_read_access(root)?;
            for name in ["dict", "x86"]
                .into_iter()
                .chain(payload::FILES.iter().copied())
            {
                system::check_application_read_access(&root.join(name))?;
            }
            progress(90);
            if let Err(error) = publish(root, size) {
                if !upgrade {
                    let _ = system::unpublish();
                }
                for (view, path) in [X64, X86].into_iter().zip(&previous) {
                    let _ = system::restore_com(view, path.as_deref());
                }
                return Err(error);
            }
        }
        progress(98);
        changes.commit(retire)?;
        progress(100);
        Ok(())
    })();
    if result.is_err() && !upgrade {
        files::remove_empty(root);
    }
    result
}

fn publish(root: &Path, size: u64) -> Result<()> {
    system::publish(root, size)?;
    system::register(X86, &X86.dll(root), false)?;
    system::register(X64, &X64.dll(root), false)
}

fn unregister(root: &Path, view: View) -> Result<()> {
    let dll = view.dll(root);
    if system::registered(view)?.is_some_and(|path| system::same_path(&path, &dll)) {
        if files::plain(&dll, false)? {
            system::register(view, &dll, true)?;
        } else {
            system::restore_com(view, None)?;
        }
    }
    Ok(())
}

fn uninstall(
    root: &Path,
    real: bool,
    purge: bool,
    retire: &impl Fn(&Path) -> Result<()>,
    progress: &dyn Fn(u32),
) -> Result<()> {
    for dir in ["dict", "x86"] {
        files::plain(&root.join(dir), true)?;
    }
    files::retire_parked(root, retire)?;
    if real {
        unregister(root, X86)?;
        unregister(root, X64)?;
        system::unpublish()?;
    }
    progress(55);
    if purge && real {
        system::delete_current_user_data()?;
    }
    Changes::apply(root, None)?.commit(retire)?;
    files::remove_empty(root);
    progress(100);
    Ok(())
}

fn perform(options: Options) -> Result<()> {
    let real = options.test_root.is_none();
    let root = if let Some(path) = &options.test_root {
        system::test_root(path)?
    } else {
        system::require_x64()?;
        system::install_root()?
    };
    let _lock = system::Lock::acquire((!real).then_some(root.as_path()))?;
    let upgrade = files::installed(&root)?;
    if options.uninstall && !upgrade {
        return Err(ui::NOT_INSTALLED.into());
    }
    let previous = if real && !options.uninstall {
        Some([system::registered(X64)?, system::registered(X86)?])
    } else {
        None
    };
    let development = previous.as_ref().is_some_and(|paths| {
        [X64, X86].into_iter().zip(paths).any(|(view, path)| {
            path.as_ref()
                .is_some_and(|path| !system::same_path(path, &view.dll(&root)))
        })
    });
    let purge = if options.silent {
        false
    } else {
        let Some(purge) = ui::confirm(&root, options.uninstall, upgrade, development)? else {
            return Ok(());
        };
        purge
    };
    let reboot = AtomicBool::new(false);
    ui::execute(options.uninstall, options.silent, |progress| {
        let retire = |path: &Path| {
            files::retire_file(path, |path| {
                if real {
                    system::schedule_delete(path)?;
                    reboot.store(true, Relaxed);
                }
                Ok(())
            })
        };
        if options.uninstall {
            uninstall(&root, real, purge, &retire, progress)?;
            if reboot.load(Relaxed) {
                system::remove_empty_on_reboot(&root)?;
            }
        } else {
            install(
                &std::env::current_exe()?,
                &root,
                previous,
                upgrade,
                &retire,
                progress,
            )?;
        }
        Ok(())
    })?;
    ui::complete(
        &root,
        options.uninstall,
        options.silent,
        real,
        reboot.load(Relaxed),
    );
    Ok(())
}

pub fn run() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if arguments.iter().any(|arg| arg == "--check-system") {
        let result = if arguments.len() == 1 {
            system::check_system()
        } else {
            Err(ui::BAD_ARGUMENTS.into())
        };
        if let Err(error) = result {
            ui::failure(error.as_ref(), true);
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    let silent = arguments.iter().any(|arg| arg == "--silent");
    if let Err(error) = Options::parse(arguments).and_then(perform) {
        ui::failure(error.as_ref(), silent);
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_explicit_test_path_and_no_system_are_required_together() {
        let parse = |args: &[&str]| Options::parse(args.iter().map(OsString::from));
        assert!(parse(&["--no-system"]).is_err());
        assert!(parse(&["--install-dir", "fake"]).is_err());
        let options = parse(&[
            "--uninstall",
            "--install-dir",
            "fake",
            "--silent",
            "--no-system",
        ])
        .unwrap();
        assert!(options.uninstall && options.silent && options.test_root == Some("fake".into()));
    }
}
