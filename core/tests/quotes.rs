use mdcore::quotes::around;

/// Selects from `[` to `]`, or puts the caret at `|`, and says what is selected then.
fn select(marked: &str, is_code: bool, has_lone: bool) -> String {
    let start = marked.find(['|', '[']).unwrap();
    let end = marked.find(']').map_or(start, |end| end - 1);
    let text = marked.replacen(['|', '['], "", 1).replacen(']', "", if end > start { 1 } else { 0 });
    around(&text, start..end, is_code, has_lone).map_or("-", |range| &text[range]).to_string()
}

fn code(marked: &str) -> String {
    select(marked, true, false)
}

fn prose(marked: &str) -> String {
    select(marked, false, false)
}

#[test]
fn all_between_the_marks_is_selected() {
    for (text, found) in [
        ("a = \"some-text with, everything|: in it\";", "some-text with, everything: in it"),
        ("a = 'some-text| with spaces';", "some-text with spaces"),
        ("a = `x ${b}| y`;", "x ${b} y"),
        ("f(\"one\", \"t|wo\", \"three\")", "two"),
        ("\"|abc\"", "abc"),
        ("\"abc|\"", "abc"),
        ("\"මල් |පොත\"", "මල් පොත"),
    ] {
        assert_eq!((code(text), prose(text)), (found.into(), found.into()), "{text}");
    }
    assert_eq!(prose("She said “good| morning” to me"), "good morning");
    assert_eq!(prose("She said ‘it’s| late’ to me"), "it’s late");
}

#[test]
fn nothing_is_selected_outside() {
    for text in ["a| = \"b\"", "\"a\" |+ \"b\"", "\"a\"| + \"b\"", "|\"a\"", "a|", "\"|\"", "\"a| b", "a| b\""] {
        assert_eq!((code(text), prose(text)), ("-".into(), "-".into()), "{text}");
    }
}

#[test]
fn the_innermost_marks_count_first_and_then_those_around() {
    assert_eq!(code("<a onclick=\"go('x |y', 1)\">"), "x y");
    assert_eq!(code("<a onclick=\"go('[x y]', 1)\">"), "'x y'");
    assert_eq!(code("<a onclick=\"go(['x y'], 1)\">"), "go('x y', 1)");
    assert_eq!(code("<a onclick=\"[go('x y', 1)]\">"), "\"go('x y', 1)\"");
    assert_eq!(code("<a onclick=[\"go('x y', 1)\"]>"), "-");
    // A part of it is selected, and one that goes out of the inner marks.
    assert_eq!(code("\"some [other] text\""), "some other text");
    assert_eq!(code("\"go('x [y', 1]) now\""), "go('x y', 1) now");
}

#[test]
fn apostrophes_are_no_marks() {
    assert_eq!(prose("I don't know the |users' names"), "-");
    assert_eq!(prose("'I don't| know'"), "I don't know");
    assert_eq!(prose("It's \"not |mine\", isn't it?"), "not mine");
    assert_eq!(code("a = 1; // don't say 'n|ot me'"), "not me");
    assert_eq!(prose("5\" wide and \"six| high\""), "six high");
    assert_eq!(prose("\"one\" he| said \"two\""), "-");
}

#[test]
fn marks_within_the_text() {
    assert_eq!(code(r#"a = "say \"hi|\" now";"#), r#"say \"hi\" now"#);
    assert_eq!(code("where a = 'it''s| me' and b = 'c'"), "it''s me");
    // Where a backslash is only a backslash.
    assert_eq!(code("path=\"C:\\some dir|\\\""), "C:\\some dir\\");
}

#[test]
fn marks_with_letters_before_them_and_three_of_them() {
    assert_eq!(code("a = f'x |y' + rb'z'"), "x y");
    assert_eq!(code("a = f'x y' + rb'z| z'"), "z z");
    assert_eq!(code("a = \"\"\"one\n\"two\"\nth|ree\"\"\""), "one\n\"two\"\nthree");
    assert_eq!(prose("Run ``a `b` |c`` now"), "a `b` c");
}

#[test]
fn single_marks_that_stand_alone() {
    let rust = |text| select(text, true, true);
    assert_eq!(rust("fn a<'a>(b: &'a |str, c: &'a str)"), "-");
    assert_eq!(rust("fn a<'a>(b: &'a str) { \"it |is\" }"), "it is");
    assert_eq!(rust("if c == '\"' { \"it |is\" }"), "it is");
    assert_eq!(rust("if c == '\\'' { \"it |is\" }"), "it is");
}

#[test]
fn many_marks_take_no_time() {
    let start = std::time::Instant::now();
    for part in [" '", " 'a", "\"", " \"\\", "“", "`` ", "\"\"\"", "'\"`"] {
        let text = part.repeat(200_000);
        let middle = part.len() * 100_000;
        around(&text, middle..middle, true, false);
        around(&text, middle..middle, false, false);
        around(&text, middle..middle, true, true);
    }
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}
