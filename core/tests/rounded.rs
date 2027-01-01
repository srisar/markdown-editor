use mdcore::rounded::{Row, corners, joined};

fn row(line: usize, left: f32, right: f32) -> Row {
    Row { left, top: line as f32 * 24.0, right, bottom: (line + 1) as f32 * 24.0 }
}

#[test]
fn one_line_is_round() {
    assert_eq!(corners(&[row(0, 10.0, 90.0)], &[]), [[4.0; 4]]);
    assert_eq!(corners(&[row(0, 10.0, 14.0)], &[]), [[2.0; 4]]);
    let tall = Row { left: 0.0, top: 0.0, right: 90.0, bottom: 60.0 };
    assert_eq!(corners(&[tall], &[]), [[6.0; 4]]);
}

#[test]
fn lines_are_one_piece() {
    // The first starts later, and the second is longer than the third.
    let rows = [row(0, 50.0, 200.0), row(1, 0.0, 200.0), row(2, 0.0, 80.0)];
    let want = [[4.0, 4.0, -4.0, 0.0], [4.0, 0.0, 0.0, 4.0], [0.0, -4.0, 4.0, 4.0]];
    assert_eq!(corners(&rows, &[]), want);
}

#[test]
fn a_small_step_has_small_curves() {
    let rows = [row(0, 0.0, 100.0), row(1, 0.0, 104.0)];
    assert_eq!(corners(&rows, &[]), [[4.0, 4.0, 0.0, -2.0], [0.0, 2.0, 4.0, 4.0]]);
    let even = [row(0, 0.0, 100.0), row(1, 0.0, 100.3)];
    assert_eq!(corners(&even, &[]), [[4.0, 4.0, 0.0, 0.0], [0.0, 0.0, 4.0, 4.0]]);
}

#[test]
fn lines_that_do_not_touch_are_apart() {
    assert_eq!(corners(&[row(0, 0.0, 90.0), row(2, 0.0, 90.0)], &[]), [[4.0; 4]; 2]);
    // The end of a line and the start of the next one.
    assert_eq!(corners(&[row(0, 50.0, 90.0), row(1, 0.0, 30.0)], &[]), [[4.0; 4]; 2]);
    assert_eq!(corners(&[row(0, 50.0, 90.0), row(1, 0.0, 50.0)], &[]), [[4.0; 4]; 2]);
}

#[test]
fn it_goes_on_in_the_next_piece() {
    assert_eq!(corners(&[row(0, 0.0, 90.0)], &[row(1, 0.0, 90.0)]), [[4.0, 4.0, 0.0, 0.0]]);
}

#[test]
fn whole_pixels_leave_no_gaps() {
    let late = Row { top: 25.0, ..row(1, 0.0, 90.0) };
    let early = Row { top: 47.0, ..row(2, 0.0, 90.0) };
    let rows = joined(&[row(0, 0.0, 90.0), late, early]);
    assert_eq!(rows.iter().map(|row| row.bottom).collect::<Vec<_>>(), [25.0, 47.0, 72.0]);
    // Another paragraph.
    let apart = Row { top: 28.0, ..row(1, 0.0, 90.0) };
    assert_eq!(joined(&[row(0, 0.0, 90.0), apart])[0].bottom, 24.0);
}

#[test]
fn parts_of_a_line_are_joined() {
    let parts = [row(1, 0.0, 20.0), row(0, 30.0, 60.0), row(0, 0.0, 30.2), row(0, 80.0, 90.0)];
    assert_eq!(joined(&parts), [row(0, 0.0, 60.0), row(0, 80.0, 90.0), row(1, 0.0, 20.0)]);
}
