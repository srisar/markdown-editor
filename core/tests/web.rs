use mdcore::languages::{LANGUAGES, Language};
use mdcore::web::{
    ATTRIBUTES, AT_RULES, COLOURS, MEDIA, PROPERTIES, PSEUDO, TAGS, VALUES, Words, words_at,
};

fn language(name: &str) -> &'static Language {
    LANGUAGES.iter().find(|language| language.name == name).unwrap()
}

fn exact(lists: &[&'static str]) -> Words {
    Words { lists: lists.to_vec(), is_exact: true, is_prose: false }
}

fn nothing() -> Words {
    Words::default()
}

#[test]
fn a_style_sheet_has_properties_before_a_colon_and_values_after_it() {
    let at = |before| words_at(language("CSS"), before);
    for before in [".a {\n  ", ".a { color: red; ", ".a { b: 1; } .c {\n", "@font-face { ", ".a { b {} "] {
        assert_eq!(at(before), exact(&[PROPERTIES]), "{before}");
    }
    for before in [".a { display: ", ".a { margin:", ".a { border: 1px solid ", ":root { --main: ", "a{width : "] {
        assert_eq!(at(before), exact(&[VALUES, COLOURS]), "{before}");
    }
    for before in [".a { color: ", ".a { background-color:", "path { fill: ", "a{color : "] {
        assert_eq!(at(before), exact(&[COLOURS, VALUES]), "{before}");
    }
}

#[test]
fn a_style_sheet_has_tags_and_states_before_a_block() {
    let at = |before| words_at(language("CSS"), before);
    for before in ["", ".a { color: red; }\n", "ul > ", ".a, ", "@media (min-width: 9px) {\n  ", "a:hover "] {
        assert_eq!(at(before), exact(&[TAGS]), "{before}");
    }
    for before in ["a:", "a::", "@media print { a:", "a:not(.b):"] {
        assert_eq!(at(before), exact(&[PSEUDO]), "{before}");
    }
    assert_eq!((at("@"), at(".a{} @")), (exact(&[AT_RULES]), exact(&[AT_RULES])));
    assert_eq!((at("@media "), at("@media (")), (exact(&[MEDIA]), exact(&[MEDIA])));
    // Names that are up to people.
    for before in [".", "#", ".a { color: var(--", ".a { color: #"] {
        assert_eq!(at(before), nothing(), "{before}");
    }
}

#[test]
fn a_style_sheet_with_variables_and_nested_rules() {
    for name in ["SCSS", "Less"] {
        let at = |before| words_at(language(name), before);
        assert_eq!(at("$main: "), exact(&[VALUES, COLOURS]));
        assert_eq!(at("@main: "), exact(&[VALUES, COLOURS]));
        assert_eq!(at(".a { &:"), exact(&[PSEUDO]));
        assert_eq!(at(".a { .b { color: red; }\n  "), exact(&[PROPERTIES]));
        assert_eq!(at(".a { color: $"), nothing());
    }
}

#[test]
fn a_page_has_tags_and_attributes() {
    let at = |before| words_at(language("HTML"), before);
    for before in ["<", "<p>a</", "<p>1 < 2 <"] {
        assert_eq!(at(before), exact(&[TAGS]), "{before}");
    }
    for before in ["<a ", "<a href=\"x\" ", "<a title=\"a > b\"\n  ", "<script ", "<style "] {
        assert_eq!(at(before), exact(&[ATTRIBUTES]), "{before}");
    }
    for before in ["<a href=", "<a class=\"", "<a class='b ", "<a title=\"it's "] {
        assert_eq!(at(before), nothing(), "{before}");
    }
    for before in ["", "<p>", "<p>Some ", "<br/> a < b ", "<script>a</script> ", "<style>a{}</STYLE>"] {
        assert!(at(before).is_prose, "{before}");
    }
}

#[test]
fn a_page_has_other_languages_within() {
    let page = language("PHP");
    let own = |set| page.words.iter().filter(|(other, _)| *other == set).map(|(_, words)| *words).collect();
    let at = |before| words_at(page, before);
    let script = Words { lists: own(1), ..Words::default() };
    let php = Words { lists: own(4), ..Words::default() };
    assert!(!script.lists.is_empty() && !php.lists.is_empty() && script != php);
    assert_eq!(at("<script>\n"), script);
    assert_eq!(at("<SCRIPT type=\"module\">if (a < b) "), script);
    assert_eq!((&at("<?php\n"), &at("<p><?= ")), (&php, &php));
    assert_eq!(at("<?php a(); ?><"), exact(&[TAGS]));
    assert_eq!(at("<style>\n.a { "), exact(&[PROPERTIES]));
    assert_eq!(at("<style>\n.a { color: "), exact(&[COLOURS, VALUES]));
}

#[test]
fn other_languages_have_their_words_everywhere() {
    let rust = language("Rust");
    let found = words_at(rust, "let a: ");
    assert!(!found.is_exact && !found.is_prose);
    assert!(found.iter().any(|word| word == "struct") && found.iter().any(|word| word == "String"));
}

#[test]
fn the_most_common_words_are_first() {
    let first = |list: &'static str, start: &str| list.split_whitespace().find(|word| word.starts_with(start)).unwrap();
    assert_eq!((first(PROPERTIES, "di"), first(PROPERTIES, "ba")), ("display", "background"));
    assert_eq!((first(TAGS, "se"), first(ATTRIBUTES, "hr"), first(VALUES, "fl")), ("section", "href", "flex"));
}
