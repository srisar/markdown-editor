use mdcore::bulb::{about, about_word, address_at, short};

#[test]
fn what_is_selected_is_counted() {
    assert_eq!(about("new greenhouse", 14), "2 words, 14 characters");
    assert_eq!(about("a", 1), "1 word, 1 character");
    assert_eq!(about("import a\nimport b\n", 18), "2 lines, 4 words, 18 characters");
    assert_eq!(about("import a\r\n", 10), "2 words, 10 characters");
    assert_eq!(about("{ }", 3), "2 words, 3 characters");
    assert_eq!(about(&"word ".repeat(12_345), 61_725), "12,345 words, 61,725 characters");
}

#[test]
fn the_places_of_a_word_are_counted() {
    assert_eq!(about_word("total", 7, 10_000), "total: 7 places in this file");
    assert_eq!(about_word("total", 1, 10_000), "total: only here in this file");
    assert_eq!(about_word("total", 10_001, 10_000), "total: more than 10,000 places in this file");
}

#[test]
fn long_texts_are_cut_off() {
    assert_eq!(short("example.com"), "example.com");
    let long = short(&"ම".repeat(100));
    assert_eq!((long.chars().count(), long.ends_with('…')), (60, true));
    assert_eq!(about_word(&"a".repeat(100), 2, 10).chars().count(), 60 + ": 2 places in this file".len());
}

#[test]
fn web_addresses_are_found_anywhere() {
    let find = |marked: &str| {
        let at = marked.find('|').unwrap();
        let line = marked.replace('|', "");
        address_at(&line, at..at).map_or(String::new(), |range| line[range].to_string())
    };
    assert_eq!(find("let a = \"https://exam|ple.com/a?b=c#d\";"), "https://example.com/a?b=c#d");
    assert_eq!(find("See http|s://example.com."), "https://example.com");
    assert_eq!(find("(see https://example.com/a_(b)|)"), "https://example.com/a_(b)");
    assert_eq!(find("<a href='http://a.example/x|'>"), "http://a.example/x");
    assert_eq!(find("<https://a.example|>"), "https://a.example");
    assert_eq!(find("https://a.example, https://b.exam|ple!"), "https://b.example");
    for none in ["See| https://example.com", "https://|", "xhttps://a.exa|mple", "https://a.example an|d", "a|b", "|"] {
        assert_eq!(find(none), "", "{none}");
    }
    // Something else is selected as well.
    let line = "to https://a.example now";
    assert_eq!((address_at(line, 3..20), address_at(line, 0..8)), (Some(3..20), None));
}
