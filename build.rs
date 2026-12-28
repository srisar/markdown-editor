//! Compiles the vendored Scintilla and Lexilla sources and embeds the application manifest and icon.
use std::path::{Path, PathBuf};

fn main() {
    // Only needed for printing and for looking for updates. Loading them every time makes starting slower.
    for library in ["d3d11.dll", "prntvpt.dll", "winhttp.dll", "comdlg32.dll"] {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{library}");
    }
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    // The tests don't use all of them, which is no reason for a warning.
    println!("cargo:rustc-link-arg-bins=/IGNORE:4199");
    let (root, lexilla) = (Path::new("vendor/scintilla"), Path::new("vendor/lexilla"));
    let mut build = cpp();
    build.include(root.join("include")).include(root.join("src"));
    // Only the DLL build needs an entry point.
    let is_used = |path: &PathBuf| path.file_name().is_some_and(|name| name != "ScintillaDLL.cxx");
    build.files(sources(&root.join("src")).into_iter().chain(sources(&root.join("win32"))).filter(is_used));
    build.compile("scintilla");
    let mut build = cpp();
    build.include(root.join("include")).include(lexilla.join("include")).include(lexilla.join("lexlib"));
    build.files(sources(&lexilla.join("lexlib")).into_iter().chain(sources(&lexilla.join("lexers"))));
    build.file("src/lexers.cxx").compile("lexilla");
    for lib in ["user32", "gdi32", "imm32", "ole32", "oleaut32", "advapi32"] {
        println!("cargo:rustc-link-lib={lib}");
    }
    // High-DPI support and modern dialogs are switched on by the manifest.
    let manifest = std::env::current_dir().unwrap().join("app.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
    let resources = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("icon.res");
    std::fs::write(&resources, icon_resources(&std::fs::read("assets/app.ico").unwrap())).unwrap();
    println!("cargo:rustc-link-arg-bins={}", resources.display());
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=vendor/scintilla");
    println!("cargo:rerun-if-changed=vendor/lexilla");
    println!("cargo:rerun-if-changed=src/lexers.cxx");
}

fn cpp() -> cc::Build {
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++20")
        .opt_level(2)
        .define("NDEBUG", None)
        .flag_if_supported("/utf-8")
        .flag_if_supported("/EHsc")
        .warnings(false);
    build
}

fn sources(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("{} is missing: {error}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "cxx"))
        .collect();
    files.sort();
    files
}

/// The contents of a `.res` file, which the linker takes, with an icon as number 1. This is what Windows'
/// resource compiler would make, without having to find that program.
fn icon_resources(ico: &[u8]) -> Vec<u8> {
    const ICON: u16 = 3;
    const ICON_GROUP: u16 = 14;
    let number = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    // A list of the pictures, which are resources of their own.
    let mut group = ico[..6].to_vec();
    // Every such file starts with an empty resource.
    let mut out = resource(0, 0, &[]);
    for id in 1..=count {
        let entry = 6 + 16 * (id as usize - 1);
        let (len, start) = (number(entry + 8), number(entry + 12));
        out.extend(resource(ICON, id, &ico[start..start + len]));
        group.extend(&ico[entry..entry + 12]);
        group.extend(id.to_le_bytes());
    }
    out.extend(resource(ICON_GROUP, 1, &group));
    out
}

fn resource(kind: u16, id: u16, data: &[u8]) -> Vec<u8> {
    const HEADER: u32 = 32;
    let mut out = Vec::new();
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(HEADER.to_le_bytes());
    for name in [kind, id] {
        // A number instead of a name.
        out.extend(0xFFFFu16.to_le_bytes());
        out.extend(name.to_le_bytes());
    }
    out.resize(HEADER as usize, 0);
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
    out
}
