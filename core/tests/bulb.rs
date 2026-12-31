use mdcore::bulb::{Spot, about, about_word, address_at, corner, short};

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

/// Where the bulb goes if there is text in these parts: left, right, top and bottom.
fn placed(spot: Spot, texts: &[[i32; 4]]) -> (i32, i32) {
    corner(&spot, 20, 0..400, 200, |x, y| {
        !texts.iter().any(|[left, right, top, bottom]| x < *right && x + 20 > *left && y < *bottom && y + 20 > *top)
    })
}

#[test]
fn the_bulb_is_at_a_corner_without_text() {
    let spot = || Spot { left: 100, right: 150, top: 60, bottom: 90 };
    assert_eq!(placed(spot(), &[]), (150, 40));
    // The line above is longer, but begins further right.
    let above = [100, 400, 30, 60];
    assert_eq!(placed(spot(), &[above]), (80, 40));
    // It is long enough, so the bulb goes behind the text, into the middle of the line.
    let above = [0, 400, 30, 60];
    assert_eq!(placed(spot(), &[above]), (150, 65));
    let after = [150, 400, 60, 90];
    assert_eq!(placed(spot(), &[above, after]), (150, 90));
    assert_eq!(placed(spot(), &[above, after, [130, 400, 90, 120]]), (80, 90));
    // There is text everywhere.
    assert_eq!(placed(spot(), &[[0, 400, 0, 200]]), (150, 40));
}

#[test]
fn the_bulb_stays_in_sight() {
    let first = Spot { left: 100, right: 150, top: 0, bottom: 30 };
    assert_eq!(placed(first, &[]), (150, 5));
    let first = Spot { left: 100, right: 150, top: 0, bottom: 30 };
    assert_eq!(placed(first, &[[0, 400, 0, 200]]), (150, 30));
    let far = Spot { left: 100, right: 395, top: 60, bottom: 90 };
    assert_eq!(placed(far, &[]), (80, 40));
    let wide = Spot { left: 0, right: 700, top: 60, bottom: 90 };
    assert_eq!(placed(wide, &[]), (380, 40));
    let last = Spot { left: 100, right: 150, top: 170, bottom: 200 };
    assert_eq!(placed(last, &[[0, 400, 0, 200]]), (150, 150));
}
