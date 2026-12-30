use mdcore::search::{is_word, search};

fn found(query: &str) -> Vec<&'static str> {
    const NAMES: [&str; 8] = [
        "Default (Cascadia Mono)", "Arial", "Cascadia Code", "Cascadia Mono", "Fira Code", "JetBrains Mono", "Monaco", "Été",
    ];
    search(&NAMES, query).into_iter().map(|index| NAMES[index]).collect()
}

#[test]
fn an_empty_search_finds_everything_in_order() {
    assert_eq!(found("").len(), 8);
    assert_eq!(found("  ")[..2], ["Default (Cascadia Mono)", "Arial"]);
}

#[test]
fn names_that_start_with_the_search_come_first() {
    assert_eq!(found("mono"), ["Default (Cascadia Mono)", "Cascadia Mono", "JetBrains Mono"]);
    assert_eq!(found("mon"), ["Monaco", "Default (Cascadia Mono)", "Cascadia Mono", "JetBrains Mono"]);
    assert_eq!(found("c"), ["Cascadia Code", "Cascadia Mono", "Default (Cascadia Mono)", "Fira Code", "Monaco"]);
}

#[test]
fn case_spaces_and_word_order_do_not_matter() {
    assert_eq!(found("FIRACODE"), ["Fira Code"]);
    assert_eq!(found("jet brains"), ["JetBrains Mono"]);
    assert_eq!(found(" code  casc "), ["Cascadia Code"]);
    assert_eq!(found("ÉT"), ["Été"]);
}

#[test]
fn nothing_is_found_for_an_unknown_name() {
    assert!(found("zzz").is_empty());
    assert!(found("arial mono").is_empty());
}

#[test]
fn a_word_has_only_letters_digits_and_underlines() {
    for word in ["a", "max_len2", "Größe", "naïve", "தமிழ்", "සිංහල", "日本語", "µ", "क्\u{200d}ष"] {
        assert!(is_word(word), "{word}");
    }
    for text in ["", " ", "a b", "a-b", "a.b", "f()", "“a”", "a—b", "a\u{a0}b", "a\nb", "日。", "»a"] {
        assert!(!is_word(text), "{text}");
    }
}
