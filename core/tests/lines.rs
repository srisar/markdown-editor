use std::path::Path;

use mdcore::lines::*;
use mdcore::links::is_markdown;

#[test]
fn lines_are_sorted_without_regard_to_case() {
    assert_eq!(sort("b\nC\na\nB", false), "a\nB\nb\nC");
    assert_eq!(sort("b\nC\na", true), "C\nb\na");
    assert_eq!(sort("é\nz\n", false), "z\né\n");
    // Each line end stays where it is, and the last line stays without one.
    assert_eq!(sort("b\r\na\nc", false), "a\r\nb\nc");
    // The empty line at the end of a text isn't one of its lines.
    assert_eq!(sort("b\r\na\r\n", false), "a\r\nb\r\n");
    assert_eq!(["", "a", "\n"].map(|text| sort(text, false)), ["", "a", "\n"]);
}

#[test]
fn only_the_first_of_the_same_lines_stays() {
    assert_eq!(unique("a\nb\na\nB\nb"), "a\nb\nB");
    assert_eq!(unique("a\r\na\r\n"), "a\r\n");
    // Empty lines keep paragraphs apart; there is a command of its own for them.
    assert_eq!(unique("a\n\nb\n\na\n"), "a\n\nb\n\n");
}

#[test]
fn empty_lines_go_away() {
    assert_eq!(without_empty("a\n\n \t\nb\n"), "a\nb\n");
    assert_eq!(without_empty("\r\na\r\n\r\nb"), "a\r\nb");
    assert_eq!([without_empty("\n\n"), without_empty("")], ["", ""]);
}

#[test]
fn spaces_at_the_end_of_lines_go_away() {
    assert_eq!(trim_ends("a  \r\n b\t\r\n  \r\nc ", "", false), "a\r\n b\r\n\r\nc");
    // In markdown, two of them are a line break if a line of the same paragraph follows.
    assert_eq!(trim_ends("a   \nb  \n\nc  ", "", true), "a  \nb\n\nc");
    assert_eq!(trim_ends("a \nb", "", true), "a\nb");
    // The line that follows may be one that isn't to be changed.
    assert_eq!(["b", " ", ""].map(|next| trim_ends("a   \n", next, true)), ["a  \n", "a\n", "a\n"]);
}

#[test]
fn a_place_is_a_line_and_perhaps_a_column() {
    assert_eq!([place("12"), place(" 12:5 "), place("12, 5"), place("12:")], [
        Some((12, 1)),
        Some((12, 5)),
        Some((12, 5)),
        Some((12, 1)),
    ]);
    assert_eq!(["", "x", "0", "-3", "1:x", "1:2:3", "99999999999999999999"].map(place), [None; 7]);
}

#[test]
fn files_are_markdown_by_their_ending() {
    let is = |name: &str| is_markdown(Path::new(name));
    assert!(is("a.md") && is(r"C:\x\B.MD") && is("a.markdown") && is("a.mkd"));
    assert!(!is("a.txt") && !is("md") && !is("a.md.txt") && !is("README") && !is(".md"));
}
