//! The shape of selected text: round corners, as if all lines were one piece.

/// What is selected of a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// Lines this close to each other touch.
const NEAR: f32 = 0.5;
/// Two lines may be this far apart after each was put on whole pixels.
const ROUNDED_OFF: f32 = 1.5;
/// The size of a corner for the height of its line, and at most.
const SHARE: f32 = 1.0 / 6.0;
const MOST: f32 = 6.0;

/// Puts parts of a line together that touch, such as text in several fonts, and closes the gaps between lines that are
/// only there because of whole pixels.
pub fn joined(rows: &[Row]) -> Vec<Row> {
    let mut rows = rows.to_vec();
    rows.sort_by(|a, b| a.top.total_cmp(&b.top).then(a.left.total_cmp(&b.left)));
    rows.dedup_by(|next, row| {
        let is_same = (next.top - row.top).abs() < NEAR && next.left <= row.right + NEAR;
        if is_same {
            row.right = row.right.max(next.right);
            row.bottom = row.bottom.max(next.bottom);
        }
        is_same
    });
    for index in 0..rows.len() {
        let Row { top, bottom, .. } = rows[index];
        let next = rows[index + 1..].iter().find(|next| next.top - top >= NEAR);
        if let Some(next) = next.filter(|next| (next.top - bottom).abs() < ROUNDED_OFF) {
            rows[index].bottom = next.top;
        }
    }
    rows
}

/// The size of each corner: left and right at the top, and left and right at the bottom. It is negative for the curve
/// out to a longer line beside this one, and 0 where the side goes straight on. `beside` are lines that aren't drawn
/// with these.
pub fn corners(rows: &[Row], beside: &[Row]) -> Vec<[f32; 4]> {
    let all = || rows.iter().chain(beside);
    let corner = |row: &Row, is_top: bool, is_left: bool| {
        let x = if is_left { row.left } else { row.right };
        let out = if is_left { -1.0 } else { 1.0 };
        let touches = |other: &&Row| {
            let gap = if is_top { other.bottom - row.top } else { other.top - row.bottom };
            gap.abs() < NEAR
        };
        // Whether a line there goes past this place, to one side.
        let covers = |side: f32| {
            let reaches = |other: &Row| if side < 0.0 { other.left < x - NEAR } else { other.right > x + NEAR };
            let starts = |other: &Row| if side < 0.0 { other.right > x - NEAR } else { other.left < x + NEAR };
            all().filter(touches).any(|other| reaches(other) && starts(other))
        };
        let (inside, outside) = (covers(-out), covers(out));
        if inside && !outside {
            return 0.0;
        }
        let is_inner = inside && outside;
        let size = ((row.bottom - row.top) * SHARE).min(MOST);
        let across = if is_inner { out } else { -out };
        // Two curves share what is between them.
        let room = all()
            .filter(touches)
            .flat_map(|other| [other.left, other.right])
            .map(|edge| (edge - x) * across)
            .filter(|room| *room > 0.0)
            .fold(if is_inner { f32::MAX } else { row.right - row.left }, f32::min);
        size.min(room / 2.0) * if is_inner { -1.0 } else { 1.0 }
    };
    let places = [(true, true), (true, false), (false, true), (false, false)];
    rows.iter().map(|row| places.map(|(is_top, is_left)| corner(row, is_top, is_left))).collect()
}
