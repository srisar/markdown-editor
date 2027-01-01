use mdcore::completion::{Letters, Source, Suggestion, suggest};

const PLAIN: Letters = Letters { dash: false };
const DASH: Letters = Letters { dash: true };

/// What is suggested at the `|` in a text, with these words of the language and of other tabs.
fn with_tabs(letters: Letters, text: &str, language: &str, tabs: &str) -> Vec<Suggestion> {
    let (before, after) = text.split_once('|').unwrap();
    let typed = letters.typed(before).unwrap();
    let known = of_language(language).chain(tabs.split(' ').map(|word| (word, Source::Tab)));
    suggest(letters, before, after, typed, known, false, false)
}

fn at(letters: Letters, text: &str, language: &str) -> Vec<Suggestion> {
    with_tabs(letters, text, language, "")
}

fn of_language(words: &str) -> impl Iterator<Item = (&str, Source)> {
    words.split(' ').map(|word| (word, Source::Language))
}

fn words(found: &[Suggestion]) -> Vec<String> {
    let mark = |source| match source {
        Source::Text => "",
        Source::Language => "!",
        Source::Tab => "~",
    };
    found.iter().map(|one| format!("{}{}", one.word, mark(one.source))).collect()
}

fn all(words: &str) -> Vec<String> {
    words.split(' ').map(String::from).collect()
}

fn list(text: &str, language: &str) -> Vec<String> {
    words(&at(PLAIN, text, language))
}

#[test]
fn what_is_written_before_the_caret() {
    assert_eq!(PLAIN.typed("let wind_sp"), Some("wind_sp"));
    assert_eq!(PLAIN.typed("a.na"), Some("na"));
    assert_eq!(PLAIN.typed("$na"), Some("na"));
    assert_eq!(PLAIN.typed("grö"), Some("grö"));
    assert_eq!(PLAIN.typed("a "), Some(""));
    assert_eq!(PLAIN.typed(""), Some(""));
    // Numbers aren't words, nor is what follows them.
    assert_eq!((PLAIN.typed("0xff"), PLAIN.typed("10p")), (None, None));
    assert_eq!((PLAIN.typed("font-si"), DASH.typed("font-si")), (Some("si"), Some("font-si")));
    assert_eq!((DASH.typed("var(--ma"), DASH.typed("a: -")), (Some("ma"), Some("")));
}

#[test]
fn words_of_the_text_come_first_and_the_nearest_of_them_before() {
    let text = "window width wide\nwi|\nwinter";
    // The end of the last word is as near as the start of the next line.
    assert_eq!(list(text, "with while"), ["winter", "wide", "width", "window", "with!"]);
    // One that is in both is of the language, where it is in the text.
    assert_eq!(list("wide with wi|", "with window"), ["with!", "wide", "window!"]);
}

#[test]
fn the_same_letters_come_before_capitals() {
    assert_eq!(list("string String STR_MAX st|", "struct"), ["string", "struct!", "STR_MAX", "String"]);
    assert_eq!(list("string String St|", ""), ["String", "string"]);
    assert_eq!(list("Größe grö|", ""), ["Größe"]);
}

#[test]
fn what_is_being_written_is_not_suggested() {
    assert_eq!(list("wind|", ""), [""; 0]);
    assert_eq!(list("wi|nd", ""), [""; 0]);
    assert_eq!(list("wi|nd wi", ""), [""; 0]);
    assert_eq!(list("window wi|ndow", ""), ["window"]);
}

#[test]
fn a_finished_word_can_go_on() {
    assert_eq!(list("end endpoint end|", ""), ["endpoint"]);
}

#[test]
fn a_word_is_suggested_until_its_last_letter() {
    assert_eq!(list("hello hel|", ""), ["hello"]);
    assert_eq!(list("hello hell|", ""), ["hello"]);
    assert_eq!(list("hello hello|", ""), [""; 0]);
}

#[test]
fn numbers_data_and_signs_are_not_suggested() {
    let long = format!("ab{}", "c".repeat(80));
    assert_eq!(list(&format!("{long} 0abc 12 abacus a|"), "a, ab-c @abc as"), ["abacus", "as!"]);
    let found = at(DASH, "--main-size: -moz-x; main- x--; ma|", "margin-top");
    assert_eq!(words(&found), ["main", "main-size", "margin-top!"]);
}

#[test]
fn capitals_of_a_language_that_does_not_care() {
    let ask = |typed: &str| {
        let known = of_language("select set").chain([("Setup", Source::Tab)]);
        let found = suggest(PLAIN, typed, "", typed, known, true, false);
        found.into_iter().map(|one| one.word).collect::<Vec<_>>()
    };
    // Only its own words are written in capitals then.
    assert_eq!(ask("SE"), ["SELECT", "SET", "Setup"]);
    assert_eq!((ask("Se"), ask("s")), (all("select set Setup"), all("select set Setup")));
}

#[test]
fn without_a_letter_all_words_are_there() {
    assert_eq!(list("one two |", "if"), ["two", "one", "if!"]);
    let many: String = (0..500).map(|n| format!("word{n} ")).collect();
    assert_eq!(list(&format!("{many}|"), "").len(), 100);
}

#[test]
fn common_words_of_the_language_come_first() {
    assert_eq!(list("di|", "display direction"), ["display!", "direction!"]);
}

#[test]
fn words_that_belong_there_come_before_others() {
    let ask = |is_exact| {
        let before = "direction: rtl; distance di";
        words(&suggest(PLAIN, before, "", "di", of_language("display direction"), false, is_exact))
    };
    assert_eq!(ask(false), ["distance", "direction!", "display!"]);
    assert_eq!(ask(true), ["direction!", "display!", "distance"]);
}

#[test]
fn words_that_are_cut_off_are_left_out() {
    assert_eq!(PLAIN.whole("figuration two thr", true, true), " two ");
    assert_eq!(PLAIN.whole("one two", false, false), "one two");
    assert_eq!((PLAIN.whole("a-b", true, false), DASH.whole("a-b", true, false)), ("-b", ""));
}

#[test]
fn words_of_other_tabs_come_last() {
    let list = |text, language, tabs| words(&with_tabs(PLAIN, text, language, tabs));
    // Even if only those have the same small and capital letters.
    assert_eq!(list("Window wi|", "With", "width winter"), ["Window", "With!", "width~", "winter~"]);
    // They keep their order, and one that is known already isn't there twice.
    assert_eq!(list("wide wi|", "with", "winter with wide width winter"), ["wide", "with!", "winter~", "width~"]);
    assert_eq!(list("wi|", "", "main-window wi window-title WINDOW"), ["WINDOW~"]);
}

#[test]
fn the_most_used_words_of_a_text_are_first() {
    let text = "let count = other_count; // the count of all\nother_count += 1000; small(other_count); let abc; count";
    assert_eq!(PLAIN.most_used(text, 10), ["count", "other_count", "small"]);
    assert_eq!(PLAIN.most_used(text, 2), ["count", "other_count"]);
    assert_eq!(DASH.most_used("font-size --main 12px größe", 10), ["font-size", "main", "größe"]);
    assert_eq!(PLAIN.most_used(&format!("{} grö größ", "a".repeat(65)), 10), ["größ"]);
    assert!(PLAIN.most_used("", 10).is_empty());
}
