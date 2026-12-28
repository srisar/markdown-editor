use mdcore::indent::{Indent, enter, of};

const SPACES: &str = "    ";

/// The text around the caret after Enter, with `|` as the caret.
fn pressed(text: &str, unit: &str, colon: bool, is_code: bool) -> String {
    let (before, after) = text.split_once('|').unwrap();
    let done = enter(before, after, "\n", unit, colon, is_code);
    let (left, right) = done.text.split_at(done.caret);
    format!("{before}{left}|{right}{}", &after[done.skip..])
}

fn code(text: &str) -> String {
    pressed(text, SPACES, false, true)
}

#[test]
fn enter_keeps_the_indentation() {
    assert_eq!(code("  a|b"), "  a\n  |b");
    assert_eq!(code("|a"), "\n|a");
    assert_eq!(code("\ta|"), "\ta\n\t|");
    assert_eq!(code("  a: |"), "  a: \n  |");
}

#[test]
fn enter_goes_deeper_after_an_opening_bracket() {
    assert_eq!(code("  a {|"), "  a {\n      |");
    assert_eq!(code("a(  |b"), "a(  \n    |b");
    assert_eq!(pressed("\ta [|", "\t", false, true), "\ta [\n\t\t|");
    // Not in text or a comment.
    assert_eq!(pressed("  // a {|", SPACES, false, false), "  // a {\n  |");
}

#[test]
fn enter_between_brackets_makes_room() {
    assert_eq!(code("  a {|}"), "  a {\n      |\n  }");
    assert_eq!(code("a( | );"), "a( \n    |\n);");
    assert_eq!(code("a {|)"), "a {\n    |)");
    assert_eq!(code("a {| b }"), "a {\n    | b }");
}

#[test]
fn enter_goes_deeper_after_a_colon_in_some_languages() {
    assert_eq!(pressed("  if a:|", SPACES, true, true), "  if a:\n      |");
    assert_eq!(pressed("if a: |", SPACES, true, true), "if a: \n    |");
    assert_eq!(pressed("# a:|", SPACES, true, false), "# a:\n|");
}

#[test]
fn finds_the_indentation_of_a_file() {
    let spaces = |width| Some(Indent { tabs: false, width });
    assert_eq!(of("a {\n  b {\n    c\n  }\n}\n"), spaces(Some(2)));
    assert_eq!(of("a\r\n    b\r\n        c\r\n\r\nd\r\n"), spaces(Some(4)));
    assert_eq!(of("a\n\tb\n\t\tc\n"), Some(Indent { tabs: true, width: None }));
    assert_eq!(of("a\nb\n"), None);
    assert_eq!(of(""), None);
    // Stars of comments, and lines that only line up with something, don't count.
    assert_eq!(of("/*\n * a\n * b\n */\nc\n    d\n"), spaces(Some(4)));
    assert_eq!(of("f(a,\n  b)\na\n    b\nc\n    d\n"), spaces(Some(4)));
    assert_eq!(of("/*\n * a\n */\n"), None);
    // The kind that most lines have.
    assert_eq!(of("a\n\tb\n\tc\n  d\n"), Some(Indent { tabs: true, width: None }));
    assert_eq!(of("a\n b\n"), spaces(None));
}

#[test]
fn old_line_ends_count_too() {
    assert_eq!(of("a\r  b\r    c"), Some(Indent { tabs: false, width: Some(2) }));
    assert_eq!(of("a\r\n   b\r\n"), Some(Indent { tabs: false, width: Some(3) }));
}
