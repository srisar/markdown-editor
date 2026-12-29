use mdcore::minimap::{Scroll, ink, letter, nearest, part, places, row_of};

const LONG: Scroll = Scroll { lines: 10_000, first: 0, page: 40, rows: 400 };
const SHORT: Scroll = Scroll { lines: 100, first: 0, page: 40, rows: 400 };

fn at(scroll: Scroll, first: usize) -> Scroll {
    Scroll { first, ..scroll }
}

#[test]
fn a_short_text_is_all_in_the_picture() {
    assert_eq!((SHORT.top(), SHORT.shown()), (0, 0..40));
    assert_eq!((at(SHORT, 60).top(), at(SHORT, 60).shown()), (0, 60..100));
}

#[test]
fn a_long_one_moves_along_and_both_reach_the_end() {
    assert_eq!((LONG.top(), LONG.shown()), (0, 0..40));
    let end = at(LONG, 9_960);
    assert_eq!((end.top(), end.shown()), (9_600, 360..400));
    let middle = at(LONG, 4_980);
    assert_eq!((middle.top(), middle.shown()), (4_800, 180..220));
    // Further than there is, as while the text gets shorter.
    assert_eq!(at(LONG, 20_000).shown(), 360..400);
}

#[test]
fn the_box_stays_under_the_mouse() {
    for scroll in [LONG, SHORT] {
        let middle = (scroll.lines - scroll.page) / 2;
        for (from, rows) in [(0, 1), (0, 17), (0, 40), (0, 60), (middle, 20), (middle, -12)] {
            let before = at(scroll, from).shown().start as isize;
            let first = scroll.box_moved(from, rows as f32);
            let now = at(scroll, first).shown().start as isize;
            assert!((now - before - rows).abs() <= 1, "{from} by {rows} leads to {first}, from {before} to {now}");
        }
    }
    assert_eq!((LONG.box_moved(0, -5.0), LONG.box_moved(0, 9999.0)), (0, 9_960));
}

#[test]
fn taking_something_does_not_move_the_text() {
    for from in [0, 1, 278, 5_003, 9_959, 9_960] {
        assert_eq!((LONG.box_moved(from, 0.0), LONG.thumb_moved(from, 0, 1000, 30)), (from, from));
    }
    // A click far from the box, and then the mouse moves a little.
    let clicked = LONG.first_around(300.0);
    assert_eq!(clicked, 280);
    assert!(LONG.box_moved(clicked, 1.0) - clicked < 50);
}

#[test]
fn a_click_puts_its_line_in_the_middle() {
    assert_eq!(at(LONG, 4_980).first_around(100.0), 4_880);
    assert_eq!((LONG.first_around(3.0), at(LONG, 9_960).first_around(399.0)), (0, 9_960));
}

#[test]
fn the_thin_bar_goes_from_end_to_end() {
    assert_eq!(LONG.thumb(1000, 30), Some((0, 30)));
    assert_eq!(at(LONG, 9_960).thumb(1000, 30), Some((970, 30)));
    assert_eq!(SHORT.thumb(1000, 30), Some((0, 400)));
    assert_eq!((LONG.first_for_thumb(970, 1000, 30), LONG.first_for_thumb(485, 1000, 30)), (9_960, 4_980));
    assert_eq!((LONG.first_for_thumb(-9, 1000, 30), LONG.first_for_thumb(2000, 1000, 30)), (0, 9_960));
    assert_eq!((LONG.thumb_moved(0, 970, 1000, 30), LONG.thumb_moved(9_960, -485, 1000, 30)), (9_960, 4_980));
    assert_eq!((LONG.thumb_moved(4_980, -999, 1000, 30), LONG.thumb_moved(4_980, 999, 1000, 30)), (0, 9_960));
}

#[test]
fn with_nothing_to_scroll_there_is_no_box_and_no_bar() {
    for lines in [0, 1, 40] {
        let scroll = Scroll { lines, first: 0, page: 40, rows: 400 };
        assert!(!scroll.moves());
        assert_eq!((scroll.top(), scroll.thumb(1000, 30)), (0, None));
        assert_eq!((scroll.box_moved(0, 9.0), scroll.first_around(9.0), scroll.first_for_thumb(9, 1000, 30)), (0, 0, 0));
    }
}

#[test]
fn a_tiny_window_is_no_problem() {
    for (page, rows, height) in [(0, 0, 0), (40, 3, 9), (1, 1, 1)] {
        for first in [0, 50, 999] {
            let scroll = Scroll { lines: 1000, first, page, rows };
            assert!(scroll.top() <= 1000);
            assert!(scroll.box_moved(first, 2.0) <= 1000 && scroll.first_around(2.0) <= 1000);
            if let Some((at, long)) = scroll.thumb(height, 30) {
                assert!(at >= 0 && at + long <= height.max(0), "{at} {long} {height}");
            }
            scroll.first_for_thumb(5, height, 30);
            scroll.thumb_moved(first, 5, height, 30);
        }
    }
}

#[test]
fn wrapped_lines_are_divided_evenly() {
    assert_eq!([part(10, 3, 0), part(10, 3, 1), part(10, 3, 2)], [0..3, 3..6, 6..10]);
    assert_eq!((part(10, 1, 0), part(0, 1, 0), part(10, 0, 0), part(10, 2, 7)), (0..10, 0..0, 0..10, 10..10));
}

#[test]
fn a_place_in_a_wrapped_line_is_on_one_of_its_rows() {
    for (len, count) in [(10, 3), (7, 2), (100, 9), (3, 5)] {
        for at in 0..len {
            let row = row_of(len, count, at);
            assert!(part(len, count, row).contains(&at), "{at} of {len} in {count} is not on {row}");
        }
    }
    assert_eq!((row_of(10, 1, 4), row_of(0, 1, 0), row_of(10, 0, 5), row_of(10, 3, 10)), (0, 0, 0, 2));
}

#[test]
fn marks_are_spread_over_the_whole_strip() {
    assert_eq!(places(&[0, 50, 99], 100, 200), [0, 100, 198]);
    // Many at one place are one mark.
    assert_eq!(places(&[0, 0, 1, 2, 5_000, 9_999], 10_000, 100), [0, 50, 99]);
    assert_eq!(places(&(0..10_000).collect::<Vec<_>>(), 10_000, 300).len(), 300);
    // While the text gets shorter, or without any room.
    assert_eq!(places(&[7], 3, 100), [100]);
    assert_eq!((places(&[1], 0, 100), places(&[1], 9, 0), places(&[], 9, 9)), (vec![], vec![], vec![]));
}

#[test]
fn a_click_takes_the_nearest_mark() {
    let rows = [3, 10, 10, 20];
    let near = [3.0, 6.0, 7.0, 19.0, 21.5].map(|row| nearest(&rows, row, 4.0));
    assert_eq!(near, [Some(0), Some(0), Some(1), Some(3), Some(3)]);
    assert_eq!([0.0, 14.9, 24.1].map(|row| nearest(&rows, row, 2.0)), [None; 3]);
    assert_eq!(nearest(&[], 1.0, 9.0), None);
}

/// Columns of the letters that leave something, and how much.
fn marks(text: &str) -> Vec<(usize, usize, u32)> {
    let mut found = Vec::new();
    ink(text.as_bytes(), 0, 4, |byte, column, amount| found.push((byte, column, amount)));
    found
}

#[test]
fn letters_leave_ink() {
    let places = |text| marks(text).into_iter().map(|(byte, column, _)| (byte, column)).collect::<Vec<_>>();
    assert_eq!(places("a b"), [(0, 0), (2, 2)]);
    assert_eq!(places("\ta\tb"), [(1, 4), (3, 8)]);
    assert_eq!(places("é日x"), [(0, 0), (2, 1), (5, 2)]);
    assert_eq!(places(" \r\n"), []);
    // A part of a wrapped line can start inside a letter.
    let mut found = Vec::new();
    ink(&"éx".as_bytes()[1..], 3, 4, |byte, column, _| found.push((byte, column)));
    assert_eq!(found, [(1, 3)]);
    let amount = |text| marks(text)[0].2;
    assert!(amount(".") < amount("a") && amount("a") < amount("W"));
}

#[test]
fn a_wider_picture_has_bigger_letters() {
    assert_eq!([0, 40, 76, 114, 149].map(letter), [1; 5]);
    assert_eq!([150, 156, 224, 225, 294, 450].map(letter), [2, 2, 2, 3, 3, 6]);
}
