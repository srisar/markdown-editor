//! Compiles the vendored Scintilla sources and embeds the application manifest.
use std::path::Path;

fn main() {
    let root = Path::new("vendor/scintilla");
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++20")
        .opt_level(2)
        .define("NDEBUG", None)
        .flag_if_supported("/utf-8")
        .flag_if_supported("/EHsc")
        .warnings(false)
        .include(root.join("include"))
        .include(root.join("src"));
    for dir in ["src", "win32"] {
        let mut files: Vec<_> = std::fs::read_dir(root.join(dir))
            .expect("vendored Scintilla is missing")
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "cxx"))
            // Only the DLL build needs an entry point.
            .filter(|path| path.file_name().is_some_and(|name| name != "ScintillaDLL.cxx"))
            .collect();
        files.sort();
        build.files(files);
    }
    build.compile("scintilla");
    for lib in ["user32", "gdi32", "imm32", "ole32", "oleaut32", "advapi32"] {
        println!("cargo:rustc-link-lib={lib}");
    }
    // High-DPI support and modern dialogs are switched on by the manifest.
    let manifest = std::env::current_dir().unwrap().join("app.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=vendor/scintilla");
}
