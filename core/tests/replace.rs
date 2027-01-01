use std::path::{Path, PathBuf};

use mdcore::folder_search::{Found, Query, Results, Ticks};
use mdcore::replace::{State, Undo, apply};

fn query(needle: &str) -> Query {
    Query::new(needle, false, false).unwrap()
}

fn found(text: &str) -> Found {
    query("city").lines(text, 100)
}

/// Replaces in the lines of a text that aren't left out.
fn replaced(text: &str, left_out: &[bool], with: &str) -> String {
    let places = query("city").chosen(text, &found(text).lines, left_out, 100).unwrap();
    Undo::new(text, &places, with).0
}

#[test]
fn what_is_ticked_is_replaced_and_nothing_else() {
    let text = "The city\r\ncity City\nno\n\tcitywide\n";
    assert_eq!(replaced(text, &[false; 3], "town"), "The town\r\ntown town\nno\n\ttownwide\n");
    assert_eq!(replaced(text, &[false, true, false], "Größe"), "The Größe\r\ncity City\nno\n\tGrößewide\n");
    assert_eq!(replaced(text, &[true; 3], "town"), text);
    assert_eq!(replaced(text, &[false; 3], ""), "The \r\n \nno\n\twide\n");
    // What is new isn't looked through again.
    assert_eq!(replaced("city", &[false], "city city"), "city city");
}

#[test]
fn nothing_is_replaced_in_a_text_that_is_another_one_now() {
    let chosen = |now: &str| query("city").chosen(now, &found("a city\nb city\n").lines, &[false; 2], 100);
    assert_eq!(chosen("a city\nb city\n").unwrap(), [2..6, 9..13]);
    // Other lines don't matter, if those that were listed are where they were.
    assert_eq!(chosen("a city\nb city\nc\n").unwrap(), [2..6, 9..13]);
    for now in ["", "a city\n", "\na city\nb city\n", "a city\nb city!\n", "a city\nb city\ncity\n"] {
        assert_eq!(chosen(now), None, "{now:?}");
    }
    // Of a search that ended there, only the first ones are known.
    let first = query("city").lines("city city\ncity", 1);
    assert_eq!(query("city").chosen("city city\ncity", &first.lines, &[false], 1).unwrap(), [0..4]);
}

#[test]
fn it_can_be_taken_back() {
    let text = "City, city\nund Größe der CITY";
    let places = query("city").chosen(text, &found(text).lines, &[false; 2], 100).unwrap();
    for with in ["", "town", "Größe", "city city"] {
        let (now, undo) = Undo::new(text, &places, with);
        assert_eq!(undo.count(), 3);
        assert_eq!((undo.state(text), undo.state(&now)), (State::Before, State::After));
        assert_eq!(undo.state(&format!("{now} ")), State::Other);
        assert_eq!(apply(&now, &undo.edits()), text);
    }
}

fn results(files: &[(&str, &str)]) -> Results {
    let mut results = Results::default();
    for (path, text) in files {
        results.add(PathBuf::from(path), found(text));
    }
    results
}

#[test]
fn ticks_of_lines_and_files() {
    let mut results = results(&[("a", "city city\ncity"), ("b", "city")]);
    assert_eq!((results.chosen(), results.ticks(0)), ((4, 2), Ticks::All));
    results.leave_out(0, Some(0), true);
    assert_eq!((results.chosen(), results.ticks(0)), ((2, 2), Ticks::Some));
    assert_eq!((results.is_left_out(0, 0), results.is_left_out(0, 1)), (true, false));
    results.leave_out(0, None, true);
    assert_eq!((results.chosen(), results.ticks(0)), ((1, 1), Ticks::None));
    results.leave_out(0, None, false);
    assert_eq!((results.chosen(), results.ticks(0)), ((4, 2), Ticks::All));
}

#[test]
fn what_was_left_out_stays_so_when_the_text_changes() {
    let left_out = |text: &str, line: usize, now: &str| {
        let mut results = results(&[("a", text)]);
        results.leave_out(0, Some(line), true);
        results.update(Path::new("A"), found(now));
        let count = results.files().first().map_or(0, |file| file.lines.len());
        (0..count).filter(|line| results.is_left_out(0, *line)).collect::<Vec<_>>()
    };
    let text = "city\ncity\nb city\ncity";
    // Lines above it, and the same line somewhere else.
    assert_eq!(left_out(text, 1, "x\ncity\ncity\nb city\ncity"), [1]);
    assert_eq!(left_out(text, 3, "city\ncity\nb city\ncity\nx"), [3]);
    assert_eq!(left_out(text, 1, "city city\ncity\ncity\nb city\ncity"), [2]);
    // The line itself.
    assert_eq!(left_out(text, 2, "city\ncity\nbb city\ncity"), [2]);
    // The others were replaced.
    assert_eq!(left_out(text, 2, "town\ntown\nb city\ntown"), [0]);
    assert_eq!(left_out("a city\nb city\nc city", 1, "b city"), [0]);
    assert_eq!(left_out(text, 2, ""), []);
}

#[test]
fn what_was_left_out_stays_so_in_the_next_search() {
    let texts = [("a", "city\nb city"), ("b", "city"), ("c", "city")];
    let mut before = results(&texts);
    before.leave_out(0, Some(1), true);
    before.leave_out(2, None, true);
    let mut left_out = before.left_out(Vec::new());
    let mut now = results(&[("b", "city"), ("C", "city")]);
    now.leave_out_again(&mut left_out);
    assert_eq!((now.chosen(), left_out.len()), ((1, 1), 1));
    // Another search starts before this one is done.
    left_out = now.left_out(left_out);
    assert_eq!(left_out.len(), 2);
    now = results(&[("b", "city"), ("C", "city")]);
    now.leave_out_again(&mut left_out);
    assert_eq!((now.chosen(), left_out.len()), ((1, 1), 1));
    now.add("a".into(), found("city\n\nb city"));
    now.add("d".into(), found("city"));
    now.leave_out_again(&mut left_out);
    assert!(left_out.is_empty());
    assert_eq!((now.chosen(), now.ticks(1), now.ticks(2)), ((3, 3), Ticks::None, Ticks::Some));
    assert!(now.is_left_out(2, 1));
}
