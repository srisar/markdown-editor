use mdcore::pairs::*;

const ALL: On = On { brackets: true, apostrophes: true, marks: true };
const BRACKETS: On = On { brackets: true, apostrophes: true, marks: false };
const MARKS: On = On { brackets: false, apostrophes: true, marks: true };

/// Types `keys` one by one into a line. `|` is the caret; `<` and `>` in it hold a selection.
fn write(line: &str, keys: &str, on: On) -> String {
    let (mut before, mut after) = line.split_once('|').map(|(b, a)| (b.to_string(), a.to_string())).unwrap();
    for key in keys.chars() {
        match typed(key, &before, "", &after, on) {
            Typed::Plain => before.push(key),
            Typed::Skip => before.push(after.remove(0)),
            Typed::Pair(close) => {
                before.push(key);
                after.insert_str(0, &close);
            }
            Typed::Surround(..) => panic!("nothing is selected"),
        }
    }
    format!("{before}|{after}")
}

#[test]
fn brackets_and_quotes_close_themselves() {
    assert_eq!(write("|", "(a", BRACKETS), "(a|)");
    assert_eq!(write("|", "[a](b", BRACKETS), "[a](b|)");
    assert_eq!(write("say |", "\"hi\" 'x'", BRACKETS), "say \"hi\" 'x'|");
    assert_eq!(write("- |", "[ ] a", BRACKETS), "- [ ] a|");
    assert_eq!(write("(|)", "{", BRACKETS), "({|})");
}

#[test]
fn nothing_is_added_where_it_would_be_in_the_way() {
    // Apostrophes, before a word, and after a backslash.
    assert_eq!(write("don|", "'t", ALL), "don't|");
    assert_eq!(write("|word", "(", ALL), "(|word");
    assert_eq!(write("|word", "\"", ALL), "\"|word");
    assert_eq!(write("\\|", "[", ALL), "\\[|");
    assert_eq!(write("\\|", "*", ALL), "\\*|");
    assert_eq!(write("2|", "*3", ALL), "2*3|");
    assert_eq!(write("snake|", "_case", ALL), "snake_case|");
    assert_eq!(write("**bold text.|", "**", ALL), "**bold text.**|");
    assert_eq!(write("|", "a :) b", ALL), "a :) b|");
}

#[test]
fn a_closing_bracket_is_added_while_one_is_missing() {
    assert_eq!(write("f(g(x|)", ")", ALL), "f(g(x)|)");
    assert_eq!(write("f(g(x)|)", ")", ALL), "f(g(x))|");
}

#[test]
fn marks_close_themselves_and_grow() {
    assert_eq!(write("a |", "*b*", MARKS), "a *b*|");
    assert_eq!(write("a |", "**b", MARKS), "a **b|**");
    assert_eq!(write("a |", "**b** c", MARKS), "a **b** c|");
    assert_eq!(write("a |", "~~b~~", MARKS), "a ~~b~~|");
    assert_eq!(write("a |", "`b`", MARKS), "a `b`|");
    assert_eq!(write("|", "_b_", MARKS), "_b_|");
    // Before existing marks, these belong to the text that follows.
    assert_eq!(write("|*b*", "*", MARKS), "*|*b*");
}

#[test]
fn bullets_and_fences_stay_easy_to_type() {
    assert_eq!(write("|", "* a", ALL), "* a|");
    assert_eq!(write("  |", "* a", ALL), "  * a|");
    assert_eq!(write("> |", "* a", ALL), "> * a|");
    assert_eq!(write("|", "**a**", ALL), "**a**|");
    assert_eq!(write("|", "```rust", ALL), "```rust|");
}

#[test]
fn each_kind_can_be_turned_off() {
    assert_eq!(write("|", "a (*b", BRACKETS), "a (*b|)");
    assert_eq!(write("|", "a (*b", MARKS), "a (*b|*");
    let off = On { brackets: false, apostrophes: true, marks: false };
    assert_eq!(write("|", "a (\"*b", off), "a (\"*b|");
    assert_eq!(typed('(', "", "x", "", off), Typed::Plain);
}

#[test]
fn a_selection_is_surrounded() {
    assert_eq!(typed('(', "a", "sel", "b", ALL), Typed::Surround('(', ')'));
    assert_eq!(typed('"', "a", "sel", "b", ALL), Typed::Surround('"', '"'));
    assert_eq!(typed('*', "", "sel", "", ALL), Typed::Surround('*', '*'));
    assert_eq!(typed('*', "", "sel", "", BRACKETS), Typed::Plain);
    assert_eq!(typed('x', "", "sel", "", ALL), Typed::Plain);
    // Closing characters replace the selection, as do marks across lines.
    assert_eq!(typed(')', "", "sel", "", ALL), Typed::Plain);
    assert_eq!(typed('*', "", "one\ntwo", "", ALL), Typed::Plain);
}

#[test]
fn backspace_removes_an_empty_pair() {
    assert!(erases_pair("a (", ")", ALL));
    assert!(erases_pair("\"", "\"", ALL));
    assert!(erases_pair("a **", "** b", ALL));
    assert!(!erases_pair("a (", " )", ALL));
    assert!(!erases_pair("a (", "]", ALL));
    assert!(!erases_pair("**b*", "*", ALL));
    assert!(!erases_pair("*", "*b*", ALL));
    assert!(!erases_pair("", ")", ALL));
    assert!(!erases_pair("(", ")", MARKS));
    assert!(!erases_pair("a *", "*", BRACKETS));
}

#[test]
fn a_lone_quote_stays_alone() {
    let lone = On { apostrophes: false, ..BRACKETS };
    assert_eq!(typed('\'', "&", "", " str", lone), Typed::Plain);
    assert_eq!(typed('\'', "", "a", "", lone), Typed::Plain);
    assert_eq!(typed('"', "", "", "", lone), Typed::Pair("\"".into()));
}
