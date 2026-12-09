use std::path::Path;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("setup.manifest");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg-bin=fusion-setup=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bin=fusion-setup=/MANIFESTUAC:NO");
        println!(
            "cargo:rustc-link-arg-bin=fusion-setup=/MANIFESTINPUT:{}",
            manifest.display()
        );
    }
}
