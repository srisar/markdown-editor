use mdcore::emoji::*;

#[test]
fn a_name_starts_with_a_colon_after_a_space() {
    assert_eq!(query("so :smi"), Some("smi"));
    assert_eq!(query(":+1"), Some("+1"));
    assert_eq!(query("(:heart_e"), Some("heart_e"));
    for before in ["", ":", ":s", "so : smi", "10:30", "http://ab", "note:that", "a ::note", ":Smile", ":smile: no"] {
        assert_eq!(query(before), None, "{before}");
    }
}

#[test]
fn suggestions_start_with_what_was_typed() {
    let names: Vec<_> = suggestions("smil").map(|(name, _)| *name).collect();
    assert!(names.contains(&"smile") && names.contains(&"smiley"), "{names:?}");
    assert!(names.iter().all(|name| name.starts_with("smil")));
    assert_eq!(suggestions("zzzz").count(), 0);
}

#[test]
fn a_full_name_is_found() {
    assert_eq!(find("tada"), Some("🎉"));
    assert_eq!(find("+1"), Some("👍"));
    assert_eq!(find("tad"), None);
}

#[test]
fn the_list_is_in_order_and_can_be_typed() {
    let all: Vec<_> = suggestions("").collect();
    assert!(all.len() > 300, "{}", all.len());
    for pair in all.windows(2) {
        assert!(pair[0].0 < pair[1].0, "{pair:?}");
    }
    for (name, emoji) in all {
        assert_eq!(query(&format!(":{name}")), Some(*name));
        assert!(!emoji.is_ascii() && emoji.chars().count() <= 7, "{name}");
    }
}
