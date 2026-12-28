//! Dividing a document into pages for printing.

/// One block of the document, from top to bottom.
#[derive(Clone, Debug)]
pub struct Piece {
    /// With the gap above it.
    pub height: f32,
    pub gap: f32,
    /// Where it can be cut, such as between two lines, from its top.
    pub breaks: Vec<f32>,
    /// Where it is cut only if a whole page is too small for it, such as inside a row of a table.
    pub spare: Vec<f32>,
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

/// The least that has to be below a heading: any other headings, and the start of what they are about.
fn following(pieces: &[Piece]) -> f32 {
    let headings = pieces.iter().take_while(|piece| piece.keep).count();
    let height: f32 = pieces[..headings].iter().map(|piece| piece.height).sum();
    height + pieces.get(headings).map_or(0.0, Piece::start)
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
            // On a page of its own it has to be with what follows, or moving it there is no use.
            let must_stay = piece.keep && !page.is_empty() && {
                let next = following(&pieces[index + 1..]);
                y + piece.height + next > room + SLACK && piece.height - piece.gap + next <= room + SLACK
            };
            let mut to = piece.height;
            if y + to - from > room + SLACK {
                let last = |places: &[f32]| {
                    places.iter().rev().copied().find(|at| *at > from && y + at - from <= room + SLACK)
                };
                // Even a whole page can be too small for what comes next.
                let end = piece.breaks.iter().copied().find(|at| *at > from).unwrap_or(piece.height);
                let is_long = end - from.max(piece.gap) > room + SLACK;
                let spare = || last(&piece.spare).filter(|_| is_long);
                to = match last(&piece.breaks).or_else(spare) {
                    Some(at) => at,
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
