use mdcore::minimap::{Scroll, ink, part};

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
fn dragging_the_box_leads_where_the_box_then_is() {
    for scroll in [LONG, SHORT] {
        for row in [0, 1, 17, 40, 60] {
            let first = scroll.first_for_box(row as f32);
            let shown = at(scroll, first).shown();
            assert!(shown.start.abs_diff(row) <= 1, "{row} leads to {first}, where it is at {}", shown.start);
        }
    }
    assert_eq!((LONG.first_for_box(-5.0), LONG.first_for_box(9999.0)), (0, 9_960));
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
}

#[test]
fn with_nothing_to_scroll_there_is_no_box_and_no_bar() {
    for lines in [0, 1, 40] {
        let scroll = Scroll { lines, first: 0, page: 40, rows: 400 };
        assert!(!scroll.moves());
        assert_eq!((scroll.top(), scroll.thumb(1000, 30)), (0, None));
        assert_eq!((scroll.first_for_box(9.0), scroll.first_around(9.0), scroll.first_for_thumb(9, 1000, 30)), (0, 0, 0));
    }
}

#[test]
fn a_tiny_window_is_no_problem() {
    for (page, rows, height) in [(0, 0, 0), (40, 3, 9), (1, 1, 1)] {
        for first in [0, 50, 999] {
            let scroll = Scroll { lines: 1000, first, page, rows };
            assert!(scroll.top() <= 1000);
            assert!(scroll.first_for_box(2.0) <= 1000 && scroll.first_around(2.0) <= 1000);
            if let Some((at, long)) = scroll.thumb(height, 30) {
                assert!(at >= 0 && at + long <= height.max(0), "{at} {long} {height}");
            }
            scroll.first_for_thumb(5, height, 30);
        }
    }
}

#[test]
fn wrapped_lines_are_divided_evenly() {
    assert_eq!([part(10, 3, 0), part(10, 3, 1), part(10, 3, 2)], [0..3, 3..6, 6..10]);
    assert_eq!((part(10, 1, 0), part(0, 1, 0), part(10, 0, 0), part(10, 2, 7)), (0..10, 0..0, 0..10, 10..10));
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
