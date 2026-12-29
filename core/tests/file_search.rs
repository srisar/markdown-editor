use std::path::Path;

use mdcore::file_search::Files;

/// Files with their paths, in the order in which they are given.
fn files(paths: &[&str]) -> Files {
    let mut files = Files::default();
    for path in paths {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let folder = files.add_folder(folder.split('/').collect());
        files.add(folder, name.into());
    }
    files
}

fn found(files: &Files, typed: &str) -> Vec<String> {
    let path = |file| files.path(file).iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/");
    files.find(typed).into_iter().map(path).collect()
}

#[test]
fn letters_are_found_anywhere_in_a_name() {
    let files = files(&["README.md", "src/main.rs", "src/app/remains.rs", "docs/plan.md"]);
    assert_eq!(found(&files, "main"), ["src/main.rs", "src/app/remains.rs"]);
    assert_eq!(found(&files, "MD"), ["README.md", "docs/plan.md"]);
    assert_eq!(found(&files, "xyz"), [""; 0]);
    // The names of folders don't count.
    assert_eq!(found(&files, "docs"), [""; 0]);
    assert_eq!(files.path(1), Path::new("src").join("main.rs"));
}

#[test]
fn without_letters_all_files_are_there() {
    let files = files(&["b.txt", "a/c.txt"]);
    assert_eq!(found(&files, ""), ["b.txt", "a/c.txt"]);
    assert_eq!(found(&files, "  "), ["b.txt", "a/c.txt"]);
    let files = self::files(&["b.txt", ".gitignore", "c.txt"]);
    assert_eq!(found(&files, ""), ["b.txt", ".gitignore", "c.txt"]);
}

#[test]
fn the_best_ones_are_first() {
    let names = ["domain.rs", "MyMain.rs", "app-main.rs", "app.main.rs", "main_window.rs", "main.rs", "main"];
    let wanted = ["main.rs", "main", "main_window.rs", "MyMain.rs", "app-main.rs", "app.main.rs", "domain.rs"];
    assert_eq!(found(&files(&names), "main"), wanted);
    assert_eq!(found(&files(&names), "main.rs")[0], "main.rs");
    // The start of a word counts wherever it is, not only at the first place with these letters.
    assert_eq!(found(&files(&["xabab.txt", "xab-ab.txt"]), "ab"), ["xab-ab.txt", "xabab.txt"]);
}

#[test]
fn several_words_all_have_to_be_there() {
    let files = files(&["tab bar.rs", "bar_of_tabs.rs", "bar.rs", "my notes.txt"]);
    assert_eq!(found(&files, "tab bar"), ["tab bar.rs", "bar_of_tabs.rs"]);
    assert_eq!(found(&files, " my  notes "), ["my notes.txt"]);
}

#[test]
fn a_slash_looks_at_the_folder_too() {
    let files = files(&["index.ts", "src/index.ts", "src/App/index.ts", "src/app/old/index.ts", "src/app.ts"]);
    assert_eq!(found(&files, "app/index"), ["src/App/index.ts"]);
    assert_eq!(found(&files, "app\\index"), ["src/App/index.ts"]);
    assert_eq!(found(&files, "app/ index"), ["src/App/index.ts", "src/app/old/index.ts"]);
    assert_eq!(found(&files, "/index"), found(&files, "index"));
}

#[test]
fn letters_of_other_languages_are_found() {
    let files = files(&["Äpfel.txt", "தமிழ்.md", "İstanbul.txt"]);
    assert_eq!(found(&files, "äPF"), ["Äpfel.txt"]);
    assert_eq!(found(&files, "மிழ்"), ["தமிழ்.md"]);
    assert_eq!(found(&files, "stan"), ["İstanbul.txt"]);
}

#[test]
fn files_can_be_put_in_order() {
    let mut files = files(&["b.txt", "x/a.txt", "a.txt"]);
    files.sort_by_key(|name| name.to_os_string());
    assert_eq!(found(&files, ""), ["x/a.txt", "a.txt", "b.txt"]);
    assert_eq!(files.len(), 3);
}
