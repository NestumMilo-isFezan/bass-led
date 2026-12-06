//! Link search path for the Swift compatibility libraries used by the
//! screencapturekit bridge. Its own build script only looks inside a full
//! Xcode install; with just the Command Line Tools the libraries live in
//! `<developer dir>/usr/lib/swift/macosx`.

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let Ok(out) = Command::new("xcode-select").arg("-p").output() else {
        return;
    };
    let dev = String::from_utf8_lossy(&out.stdout).trim().to_string();
    for dir in [
        format!("{dev}/usr/lib/swift/macosx"),
        format!("{dev}/Toolchains/XcodeDefault.xctoolchain/usr/lib/swift/macosx"),
    ] {
        if Path::new(&dir).join("libswiftCompatibility56.a").exists() {
            println!("cargo:rustc-link-search=native={dir}");
        }
    }
}
