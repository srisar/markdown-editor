use mdcore::pages::*;

/// A paragraph with lines of 10 below a gap of 5.
fn lines(count: usize) -> Piece {
    let height = 5.0 + 10.0 * count as f32;
    Piece { height, gap: 5.0, breaks: (1..count).map(|line| 5.0 + 10.0 * line as f32).collect(), keep: false }
}

fn heading() -> Piece {
    Piece { keep: true, ..lines(1) }
}

/// Every slice as its piece, where it is cut, and where it goes.
fn cut(pieces: &[Piece], room: f32) -> Vec<Vec<(usize, i32, i32, i32)>> {
    let short = |slice: &Slice| (slice.piece, slice.from as i32, slice.to as i32, slice.y as i32);
    paginate(pieces, room).iter().map(|page| page.iter().map(short).collect()).collect()
}

#[test]
fn what_fits_goes_on_one_page() {
    // At the top of a page, there is no gap.
    assert_eq!(cut(&[lines(2), lines(1)], 100.0), [vec![(0, 5, 25, 0), (1, 0, 15, 20)]]);
    assert_eq!(cut(&[lines(1), lines(1)], 25.0).len(), 1);
    assert_eq!(cut(&[], 100.0), Vec::<Vec<_>>::new());
}

#[test]
fn long_text_goes_on_between_two_lines() {
    assert_eq!(cut(&[lines(1), lines(5)], 40.0), [
        vec![(0, 5, 15, 0), (1, 0, 25, 10)],
        vec![(1, 25, 55, 0)],
    ]);
    assert_eq!(cut(&[lines(7)], 30.0), [vec![(0, 5, 35, 0)], vec![(0, 35, 65, 0)], vec![(0, 65, 75, 0)]]);
}

#[test]
fn a_heading_stays_with_what_it_is_about() {
    // Only one line of the text would fit below it.
    assert_eq!(cut(&[lines(2), heading(), lines(4)], 50.0), [
        vec![(0, 5, 25, 0)],
        vec![(1, 5, 15, 0), (2, 0, 35, 10)],
        vec![(2, 35, 45, 0)],
    ]);
    assert_eq!(cut(&[lines(2), heading(), lines(1)], 50.0), [vec![(0, 5, 25, 0), (1, 0, 15, 20), (2, 0, 15, 35)]]);
    // The last one of all has nothing to stay with.
    assert_eq!(cut(&[lines(2), heading()], 35.0).len(), 1);
    // More headings than a page has room for still come to an end.
    assert_eq!(cut(&vec![heading(); 9], 30.0).iter().map(Vec::len).sum::<usize>(), 9);
}

#[test]
fn what_is_higher_than_a_page_is_cut_anywhere() {
    let picture = Piece { height: 105.0, gap: 5.0, breaks: vec![], keep: false };
    assert_eq!(cut(&[lines(1), picture], 40.0), [
        vec![(0, 5, 15, 0)],
        vec![(1, 5, 45, 0)],
        vec![(1, 45, 85, 0)],
        vec![(1, 85, 105, 0)],
    ]);
}
