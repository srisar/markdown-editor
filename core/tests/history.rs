use std::time::{Duration, Instant};

use mdcore::history::{Step, first_text};

/// Does the steps, as somebody who types would.
fn done(text: &str, steps: &[Step], put: &str) -> String {
    let mut text = text.to_string();
    for step in steps {
        match step {
            Step::In { at, len } => text.insert_str(*at, &put[..*len]),
            Step::Out { at, bytes } => {
                assert_eq!(text[*at..*at + bytes.len()].as_bytes(), bytes);
                text.replace_range(*at..*at + bytes.len(), "");
            }
        }
    }
    text
}

fn taken(at: usize, text: &str) -> Step {
    Step::Out { at, bytes: text.as_bytes().to_vec() }
}

fn first(now: &str, steps: &[Step]) -> Option<String> {
    first_text(now.as_bytes(), steps).map(|text| String::from_utf8(text).unwrap())
}

#[test]
fn all_steps_are_taken_back() {
    let put = |at, len| Step::In { at, len };
    for (text, steps) in [
        ("", vec![]),
        ("as it was", vec![]),
        ("one two", vec![put(0, 3), put(3, 2), put(12, 1)]),
        ("one two", vec![taken(0, "one"), taken(3, "o"), put(1, 2)]),
        // At both ends by turns, and something that was put in and is gone again.
        ("zwölf Wörter", vec![put(0, 2), put(16, 3), taken(0, "xx"), taken(14, "xxx"), taken(0, "zwö"), put(3, 1)]),
        ("gone", vec![taken(0, "gone"), put(0, 5), taken(0, "xxxxx")]),
    ] {
        let now = done(text, &steps, "xxxxxxxx");
        assert_eq!(first(&now, &steps).as_deref(), Some(text), "{steps:?}");
    }
}

#[test]
fn steps_of_another_text_are_noticed() {
    assert_eq!(first("ab", &[Step::In { at: 1, len: 5 }]), None);
    assert_eq!(first("ab", &[taken(3, "x")]), None);
    assert_eq!(first("ab", &[Step::In { at: usize::MAX, len: 1 }]), None);
}

#[test]
fn a_long_history_of_a_long_text_takes_no_time() {
    // As after replacing something everywhere.
    let text = "some words in a line\n".repeat(200_000);
    let places = (0..200_000).rev().map(|line| line * 21 + 5);
    let steps: Vec<Step> = places.flat_map(|at| [taken(at, "words"), Step::In { at, len: 5 }]).collect();
    let now = text.replace("words", "other");
    let start = Instant::now();
    assert!(first(&now, &steps).unwrap() == text);
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
}
