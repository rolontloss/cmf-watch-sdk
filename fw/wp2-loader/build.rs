use std::{env, fs, path::PathBuf};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("link.ld"), include_bytes!("link.ld")).unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rerun-if-changed=link.ld");
    // the resident package for this model (scripts/build-fw packs it first): written to slot R when an app turns the
    // background watch on (src/fall.rs). Without one the loader answers FALL_WATCH with -95
    println!("cargo:rerun-if-env-changed=WP2_RESIDENT_PKG");
    let pkg = env::var_os("WP2_RESIDENT_PKG").map(|p| fs::read(&p).unwrap()).unwrap_or_default();
    if let Some(p) = env::var_os("WP2_RESIDENT_PKG") {
        println!("cargo:rerun-if-changed={}", PathBuf::from(p).display());
    }
    fs::write(out.join("resident.wp2app"), pkg).unwrap();
}
