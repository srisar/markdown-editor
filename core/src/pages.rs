//! Dividing a document into pages for printing.

/// One block of the document, from top to bottom.
#[derive(Clone, Debug)]
pub struct Piece {
    /// With the gap above it.
    pub height: f32,
    pub gap: f32,
    /// Where it can be cut, such as between two lines, from its top.
    pub breaks: Vec<f32>,
    /// Whether it stays on the page of what comes next, as headings do.
    pub keep: bool,
}

/// A part of a piece on a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slice {
    pub piece: usize,
    /// Which part it is.
    pub from: f32,
    pub to: f32,
    /// Where its top is on the page.
    pub y: f32,
}

/// Rounding must not send something to the next page.
const SLACK: f32 = 0.01;

impl Piece {
    /// The least of it that can follow a heading: two lines, if it has them.
    fn start(&self) -> f32 {
        self.breaks.get(1).copied().unwrap_or(self.height)
    }
}

/// Puts the pieces on pages that have this much room from top to bottom.
pub fn paginate(pieces: &[Piece], room: f32) -> Vec<Vec<Slice>> {
    let mut pages: Vec<Vec<Slice>> = Vec::new();
    let mut page: Vec<Slice> = Vec::new();
    let mut y = 0.0;
    for (index, piece) in pieces.iter().enumerate() {
        let mut from = 0.0;
        loop {
            // The gap is between pieces, so there is none at the top of a page.
            if page.is_empty() && from == 0.0 {
                from = piece.gap;
            }
            let next = pieces.get(index + 1).filter(|_| piece.keep).map_or(0.0, Piece::start);
            let must_stay = !page.is_empty() && y + piece.height - from + next > room + SLACK && piece.keep;
            let mut to = piece.height;
            if y + to - from > room + SLACK {
                let fits = |at: &&f32| **at > from && y + **at - from <= room + SLACK;
                to = match piece.breaks.iter().rev().find(fits) {
                    Some(at) => *at,
                    // Even a whole page is too small for it.
                    None if page.is_empty() => from + room,
                    None => from,
                };
            }
            if must_stay {
                to = from;
            }
            if to > from {
                page.push(Slice { piece: index, from, to, y });
                y += to - from;
                from = to;
            }
            if from >= piece.height {
                break;
            }
            pages.push(std::mem::take(&mut page));
            y = 0.0;
        }
    }
    if !page.is_empty() {
        pages.push(page);
    }
    pages
}
