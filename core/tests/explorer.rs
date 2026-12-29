use std::path::{Path, PathBuf};

use mdcore::explorer::{Entry, Found, Row, Tree, next_with, parent, position, width};
use mdcore::text::is_text;

fn file(name: &str) -> Entry {
    Entry { name: name.into(), is_folder: false, is_hidden: false }
}

fn folder(name: &str) -> Entry {
    Entry { is_folder: true, ..file(name) }
}

fn root() -> PathBuf {
    Path::new("Work").join("App")
}

fn at(path: &str) -> PathBuf {
    path.split('/').fold(root(), |all, name| all.join(name))
}

/// Has read everything but `docs` and `src/old`.
fn tree() -> Tree {
    let mut tree = Tree::new(root());
    let hidden = Entry { is_hidden: true, ..folder(".git") };
    tree.fill(&root(), vec![hidden, folder("docs"), folder("src"), file("README.md")]);
    tree.fill(&at("src"), vec![folder("old"), file("main.rs")]);
    tree.fill(&at(".git"), vec![file("config")]);
    tree
}

/// Each row with its depth, and `+` or `-` for folders that are closed or open.
fn shown(tree: &Tree) -> Vec<String> {
    let mark = |row: &Row| if !row.is_folder { "" } else if row.is_open { "-" } else { "+" };
    tree.rows().iter().map(|row| format!("{}{}{}", "  ".repeat(row.depth), mark(row), row.name())).collect()
}

#[test]
fn folders_open_in_place() {
    let mut tree = tree();
    assert_eq!(shown(&tree), ["+docs", "+src", "README.md"]);
    tree.open(&at("src"));
    assert_eq!(shown(&tree), ["+docs", "-src", "  +old", "  main.rs", "README.md"]);
    assert_eq!(tree.rows()[3].path, at("src/main.rs"));
    tree.close(&at("src"));
    assert_eq!(shown(&tree), ["+docs", "+src", "README.md"]);
}

#[test]
fn a_folder_that_was_not_read_yet_is_open_and_empty() {
    let mut tree = tree();
    tree.open(&at("docs"));
    assert_eq!(shown(&tree), ["-docs", "+src", "README.md"]);
    assert!(tree.fill(&at("docs"), vec![file("guide.md")]));
    assert_eq!(shown(&tree), ["-docs", "  guide.md", "+src", "README.md"]);
}

#[test]
fn reading_the_same_again_changes_nothing() {
    let mut tree = tree();
    assert!(!tree.fill(&at("src"), vec![folder("old"), file("main.rs")]));
    assert!(tree.fill(&at("src"), vec![folder("old")]));
}

#[test]
fn folders_in_a_closed_one_stay_open_unless_all_are_closed() {
    let mut tree = tree();
    tree.open(&at("src"));
    tree.open(&at("src/old"));
    tree.close(&at("src"));
    tree.open(&at("src"));
    assert_eq!(shown(&tree)[2], "  -old");
    tree.close_all();
    assert_eq!(shown(&tree), ["+docs", "+src", "README.md"]);
    tree.open(&at("src"));
    assert_eq!(shown(&tree)[2], "  +old");
}

#[test]
fn hidden_ones_are_only_there_if_wanted() {
    let mut tree = tree();
    tree.shows_hidden = true;
    assert_eq!(shown(&tree), ["+.git", "+docs", "+src", "README.md"]);
}

#[test]
fn a_file_is_shown_with_all_folders_above_it_open() {
    let mut tree = tree();
    assert_eq!(tree.reveal(&at("src/main.rs")), Found::Here(at("src/main.rs")));
    assert_eq!(shown(&tree), ["+docs", "-src", "  +old", "  main.rs", "README.md"]);
    // However the path is written, the answer is the way the tree writes it.
    let other = Path::new("work").join("APP").join("readme.MD");
    assert_eq!(tree.reveal(&other), Found::Here(at("README.md")));
}

#[test]
fn what_was_not_read_has_to_be_read_first() {
    let mut tree = tree();
    assert_eq!(tree.reveal(&at("src/old/a.rs")), Found::Unread(at("src/old")));
    tree.fill(&at("src/old"), vec![file("a.rs")]);
    assert_eq!(tree.reveal(&at("src/old/a.rs")), Found::Here(at("src/old/a.rs")));
}

#[test]
fn nothing_opens_for_a_file_that_is_somewhere_else() {
    let mut tree = tree();
    let before = shown(&tree);
    let other = Path::new("Work").join("Apple").join("README.md");
    for path in [other, root(), at("src/none.rs"), at("README.md/a"), at(".git/config")] {
        assert_eq!(tree.reveal(&path), Found::Nowhere, "{path:?}");
    }
    assert_eq!(shown(&tree), before);
}

#[test]
fn rows_know_their_folder() {
    let mut tree = tree();
    tree.open(&at("src"));
    let rows = tree.rows();
    assert_eq!([0, 1, 2, 3, 4].map(|row| parent(&rows, row)), [None, None, Some(1), Some(1), None]);
    assert_eq!(position(&rows, &at("src/main.rs")), Some(3));
    assert_eq!(position(&rows, &at("src/none.rs")), None);
}

#[test]
fn folders_that_are_open_from_last_time_are_read_one_after_another() {
    let mut tree = Tree::new(root());
    let (src, app) = (root().join("src"), root().join("src").join("app"));
    for folder in [&src, &app, &root().join("gone")] {
        tree.open(folder);
    }
    assert_eq!(tree.unread(), Vec::<PathBuf>::new(), "the root isn't there yet");
    // Until it is read, nobody can say what is gone.
    assert_eq!(tree.open_folders().len(), 3);
    tree.fill(&root(), vec![folder("src"), folder("docs"), file("a.md")]);
    assert_eq!(tree.unread(), [src.clone()]);
    tree.fill(&src, vec![folder("app")]);
    assert_eq!(tree.unread(), [app.clone()]);
    tree.fill(&app, vec![file("b.md")]);
    assert_eq!(tree.unread(), Vec::<PathBuf>::new());
    assert_eq!(tree.open_folders(), [src.clone(), app.clone()]);
    // In a closed folder, it stays open, but doesn't have to be read.
    tree.close(&src);
    assert_eq!((tree.unread().len(), tree.open_folders()), (0, vec![app]));
}

#[test]
fn a_letter_goes_from_name_to_name() {
    let mut tree = Tree::new(root());
    tree.fill(&root(), vec![folder("app"), file("Äpfel"), file("b.md"), file("App.tsx"), file("éa")]);
    let rows = tree.rows();
    assert_eq!(next_with(&rows, None, 'a'), Some(0));
    assert_eq!(next_with(&rows, Some(0), 'A'), Some(3));
    assert_eq!(next_with(&rows, Some(3), 'a'), Some(0));
    assert_eq!(next_with(&rows, Some(2), 'b'), Some(2));
    assert_eq!(next_with(&rows, Some(4), 'ä'), Some(1));
    assert_eq!(next_with(&rows, Some(4), 'x'), None);
    assert_eq!(next_with(&[], None, 'a'), None);
}

#[test]
fn the_text_keeps_its_room() {
    // Wanted, the window, the least for the panel and for the text.
    assert_eq!(width(240, 1200, 140, 320), 240);
    assert_eq!(width(240, 500, 140, 320), 180);
    assert_eq!(width(240, 459, 140, 320), 0);
}

#[test]
fn programs_and_pictures_are_not_text() {
    assert!(is_text(b"") && is_text(b"fn main() {}\r\n\t") && is_text("Zoë".as_bytes()) && is_text(b"Zo\xEB"));
    assert!(is_text(b"\xFF\xFEa\0") && is_text(b"\xFE\xFF\0a"));
    assert!(!is_text(b"MZ\x90\0\x03\0") && !is_text(b"\x89PNG\r\n\x1A\n\0\0\0\rIHDR"));
}
