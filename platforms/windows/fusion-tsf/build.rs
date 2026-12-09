use std::path::{Path, PathBuf};
use std::{env, fs};

mod icon_resources;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let ico = crate_dir.join("../../../assets/icon/fusion.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=icon_resources.rs");
    let icon = fs::read(ico).expect("read fusion.ico");
    let resource = icon_resources::encode(&icon).expect("encode fusion.ico as a Windows resource");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR")).join("fusion-icon.res");
    fs::write(&out, resource).expect("write fusion-icon.res");
    // Applies to the cdylib, settings executable, and Windows test executables.
    println!("cargo:rustc-link-arg={}", out.display());

    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rerun-if-changed=settings.manifest");
        let manifest = crate_dir.join("settings.manifest");
        println!("cargo:rustc-link-arg-bin=fusion-settings=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=fusion-settings=/MANIFESTINPUT:{}",
            manifest.display()
        );
    }
}
