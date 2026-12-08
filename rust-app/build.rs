use std::env;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=docxdrop.exe.manifest");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("TARGET").unwrap_or_default().ends_with("windows-msvc") {
        if let Ok(manifest) = Path::new("docxdrop.exe.manifest").canonicalize() {
            println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
            println!(
                "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
                manifest.display()
            );
        }
    }
}
