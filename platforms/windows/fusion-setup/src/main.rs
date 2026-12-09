#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    #[cfg(all(windows, target_arch = "x86_64"))]
    return fusion_setup::run();

    #[cfg(not(all(windows, target_arch = "x86_64")))]
    std::process::ExitCode::FAILURE
}
