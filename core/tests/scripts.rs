use mdcore::scripts::*;

/// Which pieces of the text belong to which of the chosen scripts.
fn pieces(text: &str, chosen: &[&str]) -> Vec<(String, usize)> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let chosen: Vec<usize> = chosen.iter().map(|key| find(key).unwrap()).collect();
    runs(&units, &chosen).into_iter().map(|(run, index)| (String::from_utf16_lossy(&units[run]), index)).collect()
}

#[test]
fn each_script_is_found_among_the_others() {
    let text = "Hello வணக்கம், ආයුබෝවන් 1234 café";
    assert_eq!(pieces(text, &["tamil", "sinhala"]), [("வணக்கம்".into(), 0), ("ආයුබෝවන්".into(), 1)]);
    assert_eq!(pieces(text, &["sinhala"]), [("ආයුබෝවන්".into(), 0)]);
    assert_eq!([pieces(text, &["thai"]), pieces(text, &[]), pieces("only English — é", &["tamil"])], [vec![], vec![], vec![]]);
}

#[test]
fn what_belongs_to_a_letter_stays_with_it() {
    // A joiner in the middle of a word, and one that follows something else.
    assert_eq!(pieces("ශ්\u{200D}රී x\u{200D}", &["sinhala"]), [("ශ්\u{200D}රී".into(), 0)]);
    // The sign at the end of a sentence is in the block for Hindi, but is used for Bengali as well.
    assert_eq!(pieces("বাংলা।", &["devanagari", "bengali"]), [("বাংলা।".into(), 1)]);
}

#[test]
fn letters_beyond_the_first_plane_take_two_places() {
    let units: Vec<u16> = "a𠀀b中".encode_utf16().collect();
    assert_eq!(runs(&units, &[find("chinese").unwrap()]), [(1..3, 0), (4..5, 0)]);
    // Half a letter is none.
    assert_eq!(runs(&[0xD840, 0x0B95], &[find("tamil").unwrap()]), [(1..2, 0)]);
}

#[test]
fn signs_of_chinese_and_japanese_belong_to_them() {
    // A sign that picks one of the forms of the letter before it, as in names.
    assert_eq!(pieces("葛\u{E0100}x", &["japanese"]), [("葛\u{E0100}".into(), 0)]);
    assert_eq!(pieces("㈱日本㎏", &["japanese"]), [("㈱日本㎏".into(), 0)]);
    assert_eq!(pieces("中︵ㆠ", &["chinese"]), [("中︵ㆠ".into(), 0)]);
}

#[test]
fn shared_letters_go_to_the_first_script() {
    assert_eq!(pieces("漢字かな", &["japanese", "chinese"]), [("漢字かな".into(), 0)]);
    assert_eq!(pieces("漢字かな", &["chinese", "japanese"]), [("漢字".into(), 0), ("かな".into(), 1)]);
}

#[test]
fn the_list_makes_sense() {
    for script in &SCRIPTS {
        assert_eq!(pieces(script.sample, &[script.key]), [(script.sample.to_string(), 0)], "{}", script.name);
        assert!(script.key.bytes().all(|byte| byte.is_ascii_lowercase()));
    }
    assert!(SCRIPTS.windows(2).all(|pair| pair[0].name < pair[1].name), "sorted by name");
    let mut keys: Vec<_> = SCRIPTS.iter().map(|script| script.key).collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), SCRIPTS.len());
}

#[test]
fn the_first_script_of_a_text() {
    assert_eq!(first_in("Hello — “தமிழ்” and Ω"), find("tamil"));
    assert_eq!([first_in("only English é →"), first_in("")], [None, None]);
}
