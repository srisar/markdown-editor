use mdcore::changes::{Change, changes, different_part, side_by_side};

fn found(old: &str, new: &str) -> Vec<Change> {
    let found = changes(old, new);
    // Whatever is found, it leads from one text to the other.
    let (olds, news): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let (mut built, mut at) = (Vec::new(), 0);
    for Change { old, new } in &found {
        assert!(old.start >= at && (!old.is_empty() || !new.is_empty()), "{found:?}");
        built.extend_from_slice(&olds[at..old.start]);
        assert_eq!(built.len(), new.start, "{found:?}");
        built.extend_from_slice(&news[new.clone()]);
        at = old.end;
    }
    built.extend_from_slice(&olds[at..]);
    assert_eq!(built, news);
    found
}

fn change(old: std::ops::Range<usize>, new: std::ops::Range<usize>) -> Change {
    Change { old, new }
}

#[test]
fn changed_new_and_deleted_lines() {
    assert_eq!(found("a\nb\nc\n", "a\nb\nc\n"), []);
    assert_eq!(found("a\nb\nc\n", "a\nx\nc\n"), [change(1..2, 1..2)]);
    assert_eq!(found("a\nc\n", "a\nb\nb2\nc\n"), [change(1..1, 1..3)]);
    assert_eq!(found("a\nb\nc\n", "a\nc\n"), [change(1..2, 1..1)]);
    let three = [change(0..1, 0..1), change(3..4, 3..3), change(5..5, 4..5)];
    assert_eq!(found("a\nb\nc\nd\ne\n", "x\nb\nc\ne\nf\n"), three);
    assert_eq!(found("", "a\nb\n"), [change(0..0, 0..2)]);
    assert_eq!(found("a\n", ""), [change(0..1, 0..0)]);
    assert_eq!(found("", ""), []);
}

#[test]
fn how_a_line_ends_is_no_change() {
    assert_eq!(changes("a\nb\n", "a\r\nb"), []);
    assert_eq!(changes("a\r\nb\r\nc", "a\nx\nc\n"), [change(1..2, 1..2)]);
}

#[test]
fn a_function_between_others_is_new_as_a_whole() {
    let (old, new) = ("fn a() {\n    one();\n}\n\nfn c() {\n    three();\n}\n",
        "fn a() {\n    one();\n}\n\nfn b() {\n    two();\n}\n\nfn c() {\n    three();\n}\n");
    assert_eq!(found(old, new), [change(4..4, 4..8)]);
}

#[test]
fn new_lines_go_as_far_down_as_they_can() {
    // Where the brackets are the same, the new function doesn't start with that of the one before it.
    let old = "impl A {\n    fn a() {\n        1\n    }\n}\n";
    let new = "impl A {\n    fn a() {\n        1\n    }\n\n    fn b() {\n        2\n    }\n}\n";
    assert_eq!(found(old, new), [change(4..4, 4..8)]);
    assert_eq!(found(new, old), [change(4..8, 4..4)]);
    assert_eq!(found("a\na\nb\n", "a\na\na\nc\n"), [change(2..3, 2..4)]);
}

#[test]
fn moved_and_repeated_lines() {
    found("a\nb\nc\nd\n", "d\nc\nb\na\n");
    found("a\na\na\nb\na\n", "a\nb\na\na\n");
    // Every short text against every other.
    let texts: Vec<String> = (0..3usize.pow(5))
        .map(|mut n| (0..5).map(|_| { let c = ["a\n", "b\n", ""][n % 3]; n /= 3; c }).collect())
        .collect();
    for old in &texts {
        for new in &texts {
            found(old, new);
        }
    }
}

#[test]
fn long_texts_take_no_time() {
    let start = std::time::Instant::now();
    let numbered = |step: usize| (0..60_000).map(|n| format!("line {}\n", n * step)).collect::<String>();
    // Nothing in common, all the same lines in another number, and a change in every tenth line.
    found(&numbered(1), &numbered(7).replace("line", "row"));
    found(&"x\n".repeat(50_000), &"x\ny\n".repeat(20_000));
    let old = numbered(1);
    let line = |(n, line)| if n % 10 == 3 { "new\n".into() } else { format!("{line}\n") };
    let new: String = old.lines().enumerate().map(line).collect();
    assert_eq!(found(&old, &new).len(), 6_000);
    found(&"a\nb\n".repeat(30_000), &"b\nb\na\n".repeat(20_000));
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

#[test]
fn both_texts_beside_each_other() {
    let shown = |old: &str, new: &str| -> (Vec<String>, Vec<usize>) {
        let (olds, news): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
        let (rows, starts) = side_by_side(&changes(old, new), (olds.len(), news.len()));
        let text = |lines: &[&str], line: Option<usize>| line.map_or("-".to_string(), |line| lines[line].to_string());
        let row = |row: &mdcore::changes::Pair| {
            let mark = if row.is_changed { "*" } else { "" };
            format!("{} {}{mark}", text(&olds, row.old), text(&news, row.new))
        };
        (rows.iter().map(row).collect(), starts)
    };
    let (rows, starts) = shown("a\nb\nc\nd\ne\n", "a\nx\ny\nc\ne\nf\n");
    assert_eq!(rows, ["a a", "b x*", "- y*", "c c", "d -*", "e e", "- f*"]);
    assert_eq!(starts, [1, 4, 6]);
    assert_eq!(shown("", "a\nb\n"), (vec!["- a*".into(), "- b*".into()], vec![0]));
    assert_eq!(shown("a\n", ""), (vec!["a -*".into()], vec![0]));
    assert_eq!(shown("a\n", "a\n"), (vec!["a a".into()], vec![]));
    assert_eq!(shown("", ""), (vec![], vec![]));
}

#[test]
fn what_is_different_in_two_lines() {
    let parts = |old: &str, new: &str| {
        let (one, other) = different_part(old, new);
        (old[one].to_string(), new[other].to_string())
    };
    let want = |old: &str, new: &str| (old.to_string(), new.to_string());
    assert_eq!(parts("wind: i32,", "wind: f32,"), want("i", "f"));
    assert_eq!(parts("aa", "aaa"), want("", "a"));
    assert_eq!(parts("größe", "gräße"), want("ö", "ä"));
    assert_eq!(parts("", "x"), want("", "x"));
    assert_eq!(parts("same", "same"), want("", ""));
}

#[test]
fn lines_end_where_the_editor_ends_them() {
    let all = |text: &'static str| mdcore::changes::lines(text).collect::<Vec<_>>();
    assert_eq!(all("a\r\nb\rc\n\nd"), ["a", "b", "c", "", "d"]);
    assert_eq!((all(""), all("\n"), all("ä\r"), all("a\r\n")), (vec![], vec![""], vec!["ä"], vec!["a"]));
}
