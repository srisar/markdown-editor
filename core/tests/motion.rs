use std::path::PathBuf;

use mdcore::explorer::{Row, folded};
use mdcore::motion::eased;

fn rows(names: &str) -> Vec<Row> {
    let row = |name| Row { path: PathBuf::from(name), depth: 0, is_folder: false, is_open: false };
    names.split_whitespace().map(row).collect()
}

#[test]
fn rows_that_come_or_go_in_one_place_are_found() {
    let find = |before, after| folded(&rows(before), &rows(after)).map(|at| (at.first, at.count, at.is_open));
    assert_eq!(find("a b c", "a x y b c"), Some((1, 2, true)));
    assert_eq!(find("a x y b c", "a b c"), Some((1, 2, false)));
    assert_eq!(find("a b", "a b x"), Some((2, 1, true)));
    assert_eq!(find("a b", ""), Some((0, 2, false)));
    // Nothing to see, or more than one thing.
    assert_eq!(find("a b", "a b"), None);
    assert_eq!(find("a b c", "x a b y c"), None);
    assert_eq!(find("a b c", "a x"), None);
}

#[test]
fn a_movement_starts_fast_and_ends_slowly() {
    assert_eq!((eased(0.0), eased(1.0)), (0.0, 1.0));
    assert_eq!((eased(-1.0), eased(7.0)), (0.0, 1.0));
    let steps: Vec<f64> = (0..=10).map(|step| eased(step as f64 / 10.0)).collect();
    let speeds: Vec<f64> = steps.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(speeds.windows(2).all(|pair| pair[0] > pair[1] && pair[1] > 0.0), "{speeds:?}");
}
