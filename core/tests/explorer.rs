use std::path::{Path, PathBuf};

use mdcore::explorer::{
    Changes, Entry, Found, NEW, Row, Tree, add_new, after_removing, check_name, closes_with, is_reachable, moved,
    next_with, other_part, parent, position, stem_len, straight, width,
};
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

/// The folders to read again after these names were made, deleted or are no longer used.
fn touched(tree: &Tree, names: &[&str]) -> Vec<PathBuf> {
    let mut changes = Changes::default();
    for name in names {
        changes.add(&root(), &name.split('/').collect::<PathBuf>());
    }
    tree.touched(&changes)
}

#[test]
fn a_change_touches_the_folder_it_is_in() {
    let mut tree = tree();
    tree.open(&at("src"));
    assert_eq!(touched(&tree, &["new.txt"]), [root()]);
    assert_eq!(touched(&tree, &["src/new.rs"]), [at("src")]);
    assert_eq!(touched(&tree, &["SRC/New.rs"]), [at("src")]);
    assert_eq!(touched(&tree, &["src/a.rs", "src/b.rs", "c.txt"]), [root(), at("src")]);
    assert_eq!(touched(&tree, &[]), [PathBuf::new(); 0]);
    // Nobody sees what is in a closed folder, and it is read when it opens.
    assert_eq!(touched(&tree, &["docs/new.md", "src/old/deep/new.rs", ".git/index.lock"]), [PathBuf::new(); 0]);
}

#[test]
fn another_folder_with_the_same_name_is_read_again() {
    let mut tree = tree();
    tree.open(&at("src"));
    tree.open(&at("src/old"));
    assert_eq!(touched(&tree, &["src"]), [root(), at("src"), at("src/old")]);
    assert_eq!(touched(&tree, &["src/old"]), [at("src"), at("src/old")]);
    // Only the same name, not a longer one.
    assert_eq!(touched(&tree, &["sr", "src2"]), [root()]);
}

#[test]
fn all_folders_are_read_again_if_the_changes_are_not_known() {
    let mut tree = tree();
    tree.open(&at("src"));
    let mut changes = Changes::default();
    assert!(changes.is_empty());
    changes.is_all = true;
    assert!(!changes.is_empty());
    assert_eq!(tree.touched(&changes), [root(), at("src")]);
    // Windows can tell the short name of a folder, which the tree doesn't know.
    assert_eq!(touched(&tree, &["PROGRA~1/new.txt"]), [root(), at("src")]);
    assert_eq!(touched(&tree, &["~$letter.docx"]), [root()]);
    assert_eq!(touched(&tree, &["LONGNA~1.TXT"]), [root()]);
}

#[test]
fn changes_in_skipped_folders_are_told_apart() {
    let is_seen = |names: &[&str]| {
        let mut changes = Changes::default();
        for name in names {
            changes.add(&root(), &name.split('/').collect::<PathBuf>());
        }
        changes.is_seen
    };
    assert!(!is_seen(&[".git/index.lock", "node_modules/a/b.js", "app/Node_Modules/c.js"]));
    assert!(is_seen(&[".git/index.lock", "src/main.rs"]));
}

#[test]
fn a_folder_that_comes_back_is_open_and_read_again() {
    let mut tree = tree();
    tree.open(&at("src"));
    tree.open(&at("src/old"));
    tree.fill(&at("src/old"), vec![file("a.rs")]);
    tree.fill(&root(), vec![folder("docs"), file("README.md")]);
    assert_eq!(shown(&tree), ["+docs", "README.md"]);
    assert!(!tree.was_read(&at("src")) && !tree.was_read(&at("src/old")));
    tree.fill(&root(), vec![folder("docs"), folder("src"), file("README.md")]);
    assert_eq!(shown(&tree), ["+docs", "-src", "README.md"]);
    assert_eq!(tree.unread(), [at("src")]);
    // A file with this name isn't the folder.
    tree.fill(&at("src"), vec![folder("old")]);
    tree.fill(&root(), vec![folder("docs"), file("src")]);
    assert!(!tree.was_read(&at("src")));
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

#[test]
fn names_that_windows_takes() {
    for name in ["notes.md", ".gitignore", "a b", "Zoë", "日本", "con-man.txt", "COM10", "a.b.c"] {
        assert_eq!(check_name(name).as_deref(), Ok(name));
    }
    // Windows would leave these out without a word.
    assert_eq!(check_name("  notes.md ").as_deref(), Ok("notes.md"));
    assert_eq!(check_name("notes. .").as_deref(), Ok("notes"));
    for name in ["", "  ", ".", "..", ". ."] {
        assert_eq!(check_name(name).unwrap_err(), "Type a name", "{name:?}");
    }
    for name in ["a/b", "a\\b", "a:b", "a*", "a?", "\"a", "<a", "a>", "a|b"] {
        assert!(check_name(name).unwrap_err().starts_with("A name can't have "), "{name:?}");
    }
    assert!(check_name("a\tb").is_err());
    for name in ["con", "NUL", "aux.txt", "Com1", "lpt9.a.b", "CON .txt"] {
        assert!(check_name(name).unwrap_err().starts_with("Windows keeps the name"), "{name:?}");
    }
    assert!(check_name(&"x".repeat(255)).is_ok());
    assert_eq!(check_name(&"x".repeat(256)).unwrap_err(), "This name is too long");
}

#[test]
fn the_ending_is_not_selected() {
    assert_eq!(stem_len("notes.md", false), 5);
    assert_eq!(stem_len("a.b.c", false), 3);
    assert_eq!(stem_len(".gitignore", false), 10);
    assert_eq!(stem_len("LICENSE", false), 7);
    assert_eq!(stem_len("v1.2", true), 4);
    // As Windows counts, where some letters are two.
    assert_eq!(stem_len("😀.md", false), 2);
}

#[test]
fn the_name_and_its_ending_are_selected_in_turn() {
    assert_eq!(other_part("notes.md", false, 0..5), 6..8);
    assert_eq!(other_part("notes.md", false, 6..8), 0..5);
    // From anything else, it begins with the name.
    for selected in [0..8, 3..3, 8..8, 1..5] {
        assert_eq!(other_part("notes.md", false, selected), 0..5);
    }
    assert_eq!(other_part("a.test.js", false, 0..6), 7..9);
    assert_eq!(other_part("😀.md", false, 0..2), 3..5);
    // Without an ending, there is only the name.
    let whole = [("LICENSE", false, 7), (".gitignore", false, 10), ("v1.2", true, 4), ("", false, 0)];
    for (name, is_folder, len) in whole {
        assert_eq!(other_part(name, is_folder, 0..len), 0..len, "{name:?}");
    }
    assert_eq!(other_part("notes.", false, 0..5), 0..5);
}

#[test]
fn something_new_has_a_row_in_its_folder() {
    let mut tree = tree();
    tree.open(&at("src"));
    let with = |folder: &Path, is_folder| {
        let mut rows = tree.rows();
        add_new(&mut rows, &root(), folder, is_folder).then(|| position(&rows, &folder.join(NEW)).unwrap())
    };
    // docs, src, src/old, src/main.rs, README.md
    assert_eq!(with(&root(), true), Some(0));
    assert_eq!(with(&root(), false), Some(4));
    assert_eq!(with(&at("src"), true), Some(2));
    assert_eq!(with(&at("src"), false), Some(3));
    // Closed, or not there.
    assert_eq!(with(&at("docs"), false), None);
    assert_eq!(with(&at("none"), false), None);
    let mut rows = tree.rows();
    add_new(&mut rows, &root(), &at("src"), false);
    assert_eq!((rows[3].depth, rows[3].is_folder, rows.len()), (1, false, 6));
    let mut rows = Vec::new();
    assert!(add_new(&mut rows, &root(), &root(), false));
    assert_eq!((rows[0].depth, rows.len()), (0, 1));
}

#[test]
fn a_new_file_comes_after_the_last_open_folder() {
    let mut tree = Tree::new(root());
    tree.fill(&root(), vec![folder("src")]);
    tree.fill(&at("src"), vec![file("a.rs")]);
    tree.open(&at("src"));
    let mut rows = tree.rows();
    assert!(add_new(&mut rows, &root(), &root(), false));
    assert_eq!(rows.iter().map(|row| row.depth).collect::<Vec<_>>(), [0, 1, 0]);
}

#[test]
fn a_renamed_folder_stays_open_with_all_in_it() {
    let mut tree = tree();
    tree.open(&at("src"));
    tree.open(&at("src/old"));
    tree.fill(&at("src/old"), vec![file("a.rs")]);
    tree.rename(&at("src"), &at("code"));
    assert_eq!(shown(&tree), ["+docs", "-code", "  -old", "    a.rs", "  main.rs", "README.md"]);
    assert_eq!(tree.open_folders(), [at("code"), at("code/old")]);
    assert!(!tree.was_read(&at("src")));
    tree.rename(&at("README.md"), &at("Readme.md"));
    assert_eq!(shown(&tree).last().unwrap(), "Readme.md");
}

#[test]
fn what_is_deleted_leaves_the_tree() {
    let mut tree = tree();
    tree.open(&at("src"));
    tree.fill(&at("src/old"), vec![]);
    tree.remove(&at("src"));
    assert_eq!(shown(&tree), ["+docs", "README.md"]);
    assert!(!tree.was_read(&at("src")) && !tree.was_read(&at("src/old")));
    assert_eq!(tree.open_folders(), Vec::<PathBuf>::new());
}

#[test]
fn paths_follow_a_new_name() {
    let (from, to) = (at("src"), at("code"));
    assert_eq!(moved(&at("src"), &from, &to), Some(at("code")));
    assert_eq!(moved(&at("src/old/a.rs"), &from, &to), Some(at("code/old/a.rs")));
    assert_eq!(moved(&at("SRC/Main.rs"), &from, &to), Some(at("code/Main.rs")));
    for other in [root(), at("src2"), at("docs/src"), at("sr")] {
        assert_eq!(moved(&other, &from, &to), None, "{other:?}");
    }
}

#[test]
fn after_deleting_the_next_one_is_selected() {
    let mut tree = tree();
    tree.open(&at("src"));
    let rows = tree.rows();
    // docs, src, src/old, src/main.rs, README.md
    let next = |row| after_removing(&rows, row).map(|row: usize| rows[row].name().into_owned());
    assert_eq!(next(0).as_deref(), Some("src"));
    assert_eq!(next(1).as_deref(), Some("README.md"));
    assert_eq!(next(2).as_deref(), Some("main.rs"));
    // The last one gives way to the one before it, or else to its folder.
    assert_eq!(next(3).as_deref(), Some("old"));
    assert_eq!(next(4).as_deref(), Some("src"));
    tree.fill(&at("src"), vec![file("main.rs")]);
    let rows = tree.rows();
    assert_eq!(after_removing(&rows, 2), Some(1));
    assert_eq!(after_removing(&rows[..1], 0), None);
}

#[test]
fn names_that_windows_would_shorten_are_not_used() {
    for name in ["notes.txt ", "notes.txt.", "notes..", "folder "] {
        assert!(!is_reachable(&Path::new(r"C:\work").join(name)), "{name:?}");
    }
    for name in ["notes.txt", ".gitignore", " notes", "a.b c"] {
        assert!(is_reachable(&Path::new(r"C:\work").join(name)), "{name:?}");
    }
    assert!(is_reachable(Path::new(r"C:\")));
}

#[test]
fn a_place_is_written_without_dots() {
    let same = |path: &str, expected: &str| assert_eq!(straight(Path::new(path)).as_path(), Path::new(expected));
    same("C:/work/site/docs/../a.md", "C:/work/site/a.md");
    same("C:/work/./site/", "C:/work/site");
    same("C:/../../a.md", "C:/a.md");
    same("../a.md", "../a.md");
    same("../../a.md", "../../a.md");
    same("//server/share/x/../../a.md", "//server/share/a.md");
    // Such names are from other systems, and have to stay as they are.
    same("C:/work/x/../name. ", "C:/work/name. ");
}

#[test]
fn only_the_files_of_a_folder_close_with_it() {
    let site = Path::new("C:/work/site");
    let closes = |path: &str, next: Option<&str>| closes_with(Path::new(path), site, next.map(Path::new));
    for path in ["C:/work/site/a.md", "C:/work/site/docs/more/b.md", "c:/Work/SITE/a.md"] {
        assert!(closes(path, None), "{path}");
        assert!(closes(path, Some("C:/work/other")), "{path}");
    }
    for path in ["C:/work/a.md", "C:/work/site2/a.md", "C:/work/site.md", "D:/work/site/a.md"] {
        assert!(!closes(path, None), "{path}");
    }
    // A link can lead out of the folder, or into it.
    assert!(!closes("C:/work/site/docs/../../README.md", None));
    assert!(closes("C:/other/../work/site/a.md", None));
    // The next folder can be around this one, or in it.
    assert!(!closes("C:/work/site/a.md", Some("C:/work")));
    assert!(!closes("C:/work/site/docs/b.md", Some("C:/work/site/docs")));
    assert!(closes("C:/work/site/a.md", Some("C:/work/site/docs")));
}
