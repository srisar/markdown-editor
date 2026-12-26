use mdcore::code::{Tok::*, *};

fn show<'a>(lang: &str, text: &'a str) -> Vec<(&'a str, Tok)> {
    highlight(lang, text).into_iter().map(|(r, t)| (&text[r], t)).collect()
}

#[test]
fn c_like() {
    assert_eq!(
        show("rust", "let x = \"a\\\"b\"; // hi\nreturn 42"),
        vec![("let", Keyword), ("\"a\\\"b\"", Str), ("// hi", Comment), ("return", Keyword), ("42", Number)]
    );
    assert_eq!(show("js", "/* a\nb */ const"), vec![("/* a\nb */", Comment), ("const", Keyword)]);
}

#[test]
fn hash_comment_languages() {
    assert_eq!(show("python", "def f(): # x"), vec![("def", Keyword), ("# x", Comment)]);
    assert_eq!(show("Python", "'''a\nb'''"), vec![("'''a\nb'''", Str)]);
    assert_eq!(show("bash", "echo $# done"), vec![("done", Keyword)]);
}

#[test]
fn sql_keywords_ignore_case() {
    assert_eq!(show("sql", "select A -- c"), vec![("select", Keyword), ("-- c", Comment)]);
}

#[test]
fn identifiers_are_matched_whole() {
    assert_eq!(show("rust", "letter x1 iffy"), vec![]);
}

#[test]
fn rust_lifetimes_are_not_strings() {
    assert_eq!(show("rust", "&'a str, 'x'"), vec![("'x'", Str)]);
}

#[test]
fn unterminated_strings_stop_at_the_line_end() {
    assert_eq!(show("c", "\"abc\nint"), vec![("\"abc", Str), ("int", Keyword)]);
}

#[test]
fn unknown_or_missing_language_is_plain() {
    assert_eq!(show("", "if x"), vec![]);
    assert_eq!(show("mermaid", "if x"), vec![]);
}

#[test]
fn every_language_offered_is_known() {
    for (name, tag) in LANGUAGES {
        assert!(is_known(tag), "{name}");
    }
    assert!(!is_known("nonsense"));
}

#[test]
fn languages_have_names() {
    assert_eq!(language_name("cpp"), Some("C++"));
    assert_eq!(language_name("Rust"), Some("Rust"));
    assert_eq!(language_name("js"), Some("JavaScript"));
    assert_eq!((language_name("mermaid"), language_name("")), (None, None));
    for (short, tag) in SHORT_NAMES {
        assert!(LANGUAGES.iter().any(|language| language.1 == tag), "{tag}");
        assert!(LANGUAGES.iter().all(|language| language.1 != short), "{short}");
    }
}
