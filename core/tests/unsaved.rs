use std::time::{Duration, SystemTime};

use mdcore::languages::{Kind, named};
use mdcore::settings::Spot;
use mdcore::text::Encoding;
use mdcore::unsaved::{Head, in_order};

fn head() -> Head {
    Head {
        path: Some(r"D:\ä = b\c.rs".into()),
        kind: Kind::Code(named("Rust").unwrap()),
        encoding: Encoding::Utf16Le,
        saved_encoding: Encoding::Windows1252,
        stamp: Some((SystemTime::UNIX_EPOCH + Duration::new(1_800_000_000, 123_456_700), u64::MAX)),
        spot: Spot { line: 3, column: 2, top: 1 },
        place: 4,
        is_front: true,
    }
}

#[test]
fn a_text_comes_back_with_all_that_is_known_about_it() {
    for text in ["", "a", "\n\none\r\n\r\ntwo\r", "path=x\n\nkind=y", "ä 日本"] {
        let written = head().write(text);
        assert_eq!(Head::read(&written), Some((head(), text)));
    }
    let new = Head { path: None, kind: Kind::Plain, stamp: None, is_front: false, ..head() };
    assert_eq!(Head::read(&new.write("a")), Some((new, "a")));
}

#[test]
fn another_file_is_left_alone() {
    for text in ["", "\n\n", "one\n\ntwo", "Stryk", "path=a\n\nb"] {
        assert_eq!(Head::read(text), None, "{text:?}");
    }
    // Damaged, but the text is still worth a lot.
    let start = head().write("");
    let first = start.lines().next().unwrap();
    let file = format!("{first}\nkind=Klingon\nstamp=x\nat=9\nnew=1\n\nthe text");
    let (read, text) = Head::read(&file).unwrap();
    assert_eq!((read.path, read.kind, read.stamp, text), (None, Kind::Plain, None, "the text"));
}

#[test]
fn unsaved_texts_go_between_the_files_that_were_open() {
    let kept = |path: Option<&str>, place, is_front| Head { path: path.map(Into::into), place, is_front, ..head() };
    let files = ["a", "b", "c"].map(String::from);
    // `b` had changes, and there were two without a name, one of them in front.
    let heads = [kept(None, 4, false), kept(Some("b"), 1, false), kept(None, 0, true)];
    assert_eq!(in_order(&files, 2, &heads), (vec![Err(2), Ok(0), Err(1), Ok(2), Err(0)], 0));
    assert_eq!(in_order(&files, 2, &heads[..2]), (vec![Ok(0), Err(1), Ok(2), Err(0)], 2));
    assert_eq!(in_order(&files, 1, &[]), (vec![Ok(0), Ok(1), Ok(2)], 1));
    // The files aren't opened again, or it isn't one of them.
    assert_eq!(in_order(&[], 0, &heads), (vec![Err(2), Err(1), Err(0)], 0));
    assert_eq!(in_order(&files, 9, &[kept(Some("x"), 9, false)]), (vec![Ok(0), Ok(1), Ok(2), Err(0)], 0));
    assert_eq!(in_order(&[], 3, &[]), (vec![], 0));
}
