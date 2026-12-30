use std::path::{Path, PathBuf};

use mdcore::folder_search::{Found, Near, Query, Results, Row};

fn places(text: &str, needle: &str, case: bool, word: bool) -> Vec<usize> {
    let query = Query::new(needle, case, word).unwrap();
    query.places(text).map(|range| range.start).collect()
}

#[test]
fn finds_every_place_once() {
    assert_eq!(places("ab ab aab", "ab", true, false), [0, 3, 7]);
    assert_eq!(places("aaaa", "aa", true, false), [0, 2]);
    assert_eq!(places("", "a", false, false), [0; 0]);
    assert!(Query::new("", false, false).is_none());
}

#[test]
fn small_and_large_letters_are_the_same_unless_they_matter() {
    assert_eq!(places("City CITY city", "city", false, false), [0, 5, 10]);
    assert_eq!(places("City CITY city", "city", true, false), [10]);
    assert_eq!(places("City CITY city", "CiTy", false, false), [0, 5, 10]);
    assert_eq!(places("ÄPFEL Äpfel äpfel", "äpfel", false, false), [0, 7, 14]);
    assert_eq!(places("ÄPFEL Äpfel äpfel", "äpfel", true, false), [14]);
    assert_eq!(places("நகரம் மற்றும் நகரம்", "நகரம்", false, false), [0, 38]);
    // One of them is longer in small letters than in large ones.
    assert_eq!(places("İstanbul istanbul", "istanbul", false, false), [10]);
}

#[test]
fn whole_words_have_an_end_on_both_sides() {
    assert_eq!(places("set reset set_it set. (set) sett", "set", false, true), [0, 17, 23]);
    assert_eq!(places("a+=b a +=b", "+=", false, true), [1, 7]);
    assert_eq!(places("größe größer", "größe", false, true), [0]);
    // After one that isn't a word of its own, the next one can begin inside it.
    assert_eq!(places("xaa aa", "aa", false, true), [4]);
    // Signs aren't letters, but marks above letters belong to them.
    for text in ["cost→b", "cost€", "cost™", "cost，b", "cost😀", "cost│b"] {
        assert_eq!(places(text, "cost", false, true), [0], "{text}");
    }
    assert_eq!(places("e\u{301}t cost\u{301}", "cost", false, true), [0; 0]);
}

#[test]
fn greek_has_two_small_letters_for_one_large() {
    assert_eq!(places("ΛΌΓΟΣ λόγος", "λόγος", false, false), [0, 11]);
    assert_eq!(places("λόγος", "ΛΌΓΟΣ", false, false), [0]);
}

fn lines(text: &str, needle: &str) -> Found {
    Query::new(needle, false, false).unwrap().lines(text, usize::MAX)
}

#[test]
fn a_line_is_there_once_with_all_its_matches() {
    let found = lines("one\r\n  two city, City\rthree\ncity", "city");
    assert_eq!(found.count, 3);
    let [first, second] = &found.lines[..] else { panic!("{found:?}") };
    assert_eq!((first.number, first.at, &first.shown[..]), (1, 6, "two city, City"));
    assert_eq!(first.marks, [4..8, 10..14]);
    assert_eq!((second.number, second.at, &second.shown[..]), (3, 0, "city"));
}

#[test]
fn long_lines_are_cut_around_the_first_match() {
    let text = format!("\t{}ä city {}city", "x".repeat(500), "y".repeat(5000));
    let found = lines(&text, "city");
    let line = &found.lines[0];
    assert_eq!((found.count, line.at), (2, 504));
    assert!(line.shown.starts_with('…') && line.shown.chars().count() < 400, "{}", line.shown);
    assert_eq!(line.marks.len(), 1);
    assert_eq!(&line.shown[line.marks[0].clone()], "city");
    // Nothing that could move the text.
    assert_eq!(lines("a\tcity\u{1}", "city").lines[0].shown, "a city ");
}

#[test]
fn there_is_a_most() {
    let query = Query::new("a", false, false).unwrap();
    let found = query.lines("a a\na\na\n", 3);
    assert_eq!((found.count, found.lines.len()), (3, 2));
}

fn results(files: &[(&str, &str)]) -> Results {
    let mut results = Results::default();
    for (path, text) in files {
        results.add(PathBuf::from(path), lines(text, "a"));
    }
    results
}

#[test]
fn files_are_rows_with_their_lines_below() {
    let mut results = results(&[("src/one.rs", "a\nb\na a"), ("none.md", "b"), ("two.md", "a")]);
    let below = |file, line| Row::Line { file, line };
    let [one, two] = [0, 1].map(Row::File);
    assert_eq!(results.rows(), [one, below(0, 0), below(0, 1), Row::Gap, two, below(1, 0)]);
    assert_eq!((results.matches(), results.files().len()), (4, 2));
    results.set_open(0, false);
    assert_eq!(results.rows(), [one, two, below(1, 0)]);
    assert_eq!(results.position(Path::new("src/one.rs"), Some(2)), Some(0));
    results.set_open(0, true);
    assert_eq!(results.position(Path::new("src/one.rs"), Some(2)), Some(2));
    assert_eq!(results.position(Path::new("two.md"), None), Some(4));
    assert_eq!(results.position(Path::new("gone.md"), None), None);
}

#[test]
fn the_gap_below_an_open_file_cannot_be_selected() {
    let mut results = results(&[("one", "a"), ("two", "a"), ("three", "a")]);
    results.set_open(1, false);
    let (one, two, three) = (Row::File(0), Row::File(1), Row::File(2));
    let below = |file| Row::Line { file, line: 0 };
    assert_eq!(results.rows(), [one, below(0), Row::Gap, two, three, below(2)]);
    assert_eq!((results.beside_gap(1, true), results.beside_gap(2, true), results.beside_gap(2, false)), (1, 3, 1));
    // There is none after the last file, so this is always a row.
    assert_eq!((results.beside_gap(99, true), results.beside_gap(99, false)), (5, 5));
}

#[test]
fn all_line_numbers_have_the_same_room() {
    let far = "\n".repeat(12_000) + "a";
    let mut results = results(&[("one", "a")]);
    assert_eq!(results.digits(), 1);
    results.add("two".into(), lines(&far, "a"));
    assert_eq!(results.digits(), 5);
    // They don't move while files are closed and opened.
    results.set_open(1, false);
    assert_eq!(results.digits(), 5);
    results.update(Path::new("two"), lines("\n\n\n\n\n\n\n\n\na", "a"));
    assert_eq!(results.digits(), 2);
}

#[test]
fn the_next_match_can_be_in_the_next_file() {
    let results = results(&[("one", "a\na"), ("two", "a")]);
    assert_eq!(results.neighbour(None, true), Some(1));
    assert_eq!(results.neighbour(Some(1), true), Some(2));
    assert_eq!(results.neighbour(Some(2), true), Some(5));
    assert_eq!(results.neighbour(Some(5), true), Some(1));
    assert_eq!(results.neighbour(Some(5), false), Some(2));
    assert_eq!(results.neighbour(Some(1), false), Some(5));
    assert_eq!(results.neighbour(None, false), Some(5));
    assert_eq!(Results::default().neighbour(None, true), None);
}

#[test]
fn after_a_change_it_goes_on_where_it_was() {
    let mut results = results(&[("one", "a"), ("two", "a\na\nb\na"), ("three", "a")]);
    // [one, 0, gap, two, 0, 1, 3, gap, three, 0]
    assert_eq!(results.near(Path::new("two"), 1), Some(Near::Row(5)));
    results.update(Path::new("two"), lines("a\nb\nb\na", "a"));
    assert_eq!(results.near(Path::new("two"), 1), Some(Near::Before(5)));
    assert_eq!((results.after(5), results.before(5)), (Some(5), Some(4)));
    assert_eq!(results.near(Path::new("two"), 9), Some(Near::Before(6)));
    assert_eq!((results.after(6), results.before(6)), (Some(8), Some(5)));
    // Without the file, its place is that of the next one.
    results.update(Path::new("two"), lines("b", "a"));
    assert_eq!(results.near(Path::new("two"), 1), None);
    assert_eq!((results.after(3), results.before(3)), (Some(4), Some(1)));
    assert_eq!((results.after(99), results.before(99)), (Some(1), Some(4)));
    assert_eq!((Results::default().after(0), Results::default().before(0)), (None, None));
}

#[test]
fn a_text_that_changes_has_other_lines() {
    let mut results = results(&[("one", "a\nb"), ("two", "a")]);
    results.update(Path::new("ONE"), lines("b\na\na", "a"));
    assert_eq!((results.matches(), results.files()[0].lines[0].number), (3, 1));
    results.update(Path::new("one"), lines("b", "a"));
    assert_eq!((results.matches(), results.files().len()), (1, 1));
    results.update(Path::new("three"), lines("a", "a"));
    assert_eq!(results.files()[1].path, Path::new("three"));
    results.update(Path::new("four"), lines("b", "a"));
    assert_eq!(results.files().len(), 2);
}

#[test]
fn it_says_how_many_there_are() {
    assert_eq!(results(&[]).summary(), "No matches");
    assert_eq!(results(&[("one", "a")]).summary(), "1 match in 1 file");
    assert_eq!(results(&[("one", "a a"), ("two", "a")]).summary(), "3 matches in 2 files");
    let mut many = results(&[("one", &"a\n".repeat(12_345))]);
    assert_eq!(many.summary(), "12,345 matches in 1 file");
    many.is_cut = true;
    assert_eq!(many.summary(), "The first 12,345 matches, in 1 file");
}
