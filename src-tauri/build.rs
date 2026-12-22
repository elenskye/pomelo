use std::path::Path;
use std::process::Command;

fn main() {
    native_editor();
    tauri_build::build()
}

/// native/editor (Swift) as a static library: scripts/native.sh compiles it into OUT_DIR. Its objects name the Swift
/// system libraries they need themselves; those live in /usr/lib/swift, found at link time in the SDK.
fn native_editor() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let out = std::env::var("OUT_DIR").unwrap();
    println!("cargo:rerun-if-changed={}", root.join("native/editor/Sources").display());
    println!("cargo:rerun-if-changed={}", root.join("scripts/native.sh").display());
    let ok = Command::new("bash").arg(root.join("scripts/native.sh")).args(["lib", &out]).status().is_ok_and(|s| s.success());
    assert!(ok, "scripts/native.sh lib failed");
    let sdk = Command::new("xcrun").args(["--sdk", "macosx", "--show-sdk-path"]).output().expect("xcrun");
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-search=native={}/usr/lib/swift", String::from_utf8_lossy(&sdk.stdout).trim());
    println!("cargo:rustc-link-lib=static=pomelo_editor");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=Foundation");
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
}
