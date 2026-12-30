//! The small picture of the text beside it: which lines are in it, and where its parts lead.
use std::ops::Range;

/// All of it in lines of the screen, where a wrapped line counts several times and a folded one doesn't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scroll {
    /// How many there are, with the empty ones that can be scrolled to.
    pub lines: usize,
    /// The first one on the screen.
    pub first: usize,
    /// How many the screen has room for.
    pub page: usize,
    /// How many the picture has room for.
    pub rows: usize,
}

impl Scroll {
    /// The highest that `first` can be.
    pub fn most(&self) -> usize {
        self.lines.saturating_sub(self.page)
    }

    pub fn moves(&self) -> bool {
        self.most() > 0
    }

    /// How far the box can go down in the picture.
    fn travel(&self) -> usize {
        self.lines.min(self.rows).saturating_sub(self.page)
    }

    /// The first line in the picture.
    pub fn top(&self) -> usize {
        let most = self.most();
        if most == 0 {
            return 0;
        }
        (self.first.min(most) * (most - self.travel()) + most / 2) / most
    }

    /// The rows in the picture that are on the screen.
    pub fn shown(&self) -> Range<usize> {
        let start = self.first.min(self.most()) - self.top();
        start..start + self.page
    }

    /// What is first on the screen after the box was dragged by some rows, when `from` was first before.
    pub fn box_moved(&self, from: usize, rows: f32) -> usize {
        self.moved(from, rows as f64, self.travel() as f64)
    }

    /// The same for the thin bar and pixels.
    pub fn thumb_moved(&self, from: usize, by: i32, height: i32, least: i32) -> usize {
        let long = self.thumb(height, least).map_or(height, |(_, long)| long);
        self.moved(from, by as f64, (height - long) as f64)
    }

    /// `travel` is the whole way that something can be dragged.
    fn moved(&self, from: usize, by: f64, travel: f64) -> usize {
        let lines = if travel > 0.0 { by / travel * self.most() as f64 } else { 0.0 };
        self.limit(from as f64 + lines)
    }

    /// What is first on the screen when the line in a row of the picture is in the middle.
    pub fn first_around(&self, row: f32) -> usize {
        self.limit(self.top() as f64 + row as f64 - self.page as f64 / 2.0)
    }

    /// Where the thin bar is and how long, in a space of `height`. Not shorter than `least` if there is room.
    pub fn thumb(&self, height: i32, least: i32) -> Option<(i32, i32)> {
        let most = self.most();
        if most == 0 || height <= 0 {
            return None;
        }
        let long = (self.page as f64 / self.lines as f64 * height as f64).round() as i32;
        let long = long.max(least).min(height);
        let at = self.first.min(most) as f64 / most as f64 * (height - long) as f64;
        Some((at.round() as i32, long))
    }

    /// What is first on the screen when the thin bar is at `at`.
    pub fn first_for_thumb(&self, at: i32, height: i32, least: i32) -> usize {
        match self.thumb(height, least) {
            Some((_, long)) if long < height => self.limit(at as f64 / (height - long) as f64 * self.most() as f64),
            _ => 0,
        }
    }

    fn limit(&self, first: f64) -> usize {
        // Below zero becomes zero.
        (first.round() as usize).min(self.most())
    }
}

/// How wide a letter is in a picture of this width. If it is more than a pixel, a line of 75 letters fits.
pub fn letter(width: i32) -> i32 {
    (width / 75).max(1)
}

/// Part `index` of a line with `len` bytes that takes `count` lines on the screen.
pub fn part(len: usize, count: usize, index: usize) -> Range<usize> {
    let count = count.max(1);
    let at = |index: usize| len * index.min(count) / count;
    at(index)..at(index + 1)
}

/// Which part of such a line has the byte `at`.
pub fn row_of(len: usize, count: usize, at: usize) -> usize {
    // The last part that doesn't start after it.
    let row = if len == 0 { 0 } else { ((at + 1) * count.max(1)).div_ceil(len) - 1 };
    row.min(count.max(1) - 1)
}

/// How far down the marks for these rows are in a strip of `height` for all `lines`. Each place is there once.
pub fn places(rows: &[usize], lines: usize, height: i32) -> Vec<i32> {
    if lines == 0 || height <= 0 {
        return Vec::new();
    }
    let mut places: Vec<_> = rows.iter().map(|row| (row.min(&lines) * height as usize / lines) as i32).collect();
    places.dedup();
    places
}

/// Which of the `rows`, which go down, is the nearest to a place, if it isn't further away than `within`.
pub fn nearest(rows: &[usize], place: f64, within: f64) -> Option<usize> {
    let away = |index: usize| (rows[index] as f64 - place).abs();
    let below = rows.partition_point(|row| (*row as f64) < place);
    let above = below.checked_sub(1).map(|index| rows.partition_point(|row| *row < rows[index]));
    let both = above.into_iter().chain((below < rows.len()).then_some(below));
    let index = both.min_by(|a, b| away(*a).total_cmp(&away(*b)))?;
    (away(index) <= within).then_some(index)
}

/// Calls `draw` for each letter that leaves something in the picture, with its byte, its column and how much ink it has,
/// up to 256. The text starts at `column`.
pub fn ink(text: &[u8], mut column: usize, tab: usize, mut draw: impl FnMut(usize, usize, u32)) {
    for (at, byte) in text.iter().enumerate() {
        let amount = match byte {
            b'\t' => {
                column += tab.max(1) - column % tab.max(1);
                continue;
            }
            b'\r' | b'\n' => return,
            // The rest of a letter that has several bytes.
            0x80..=0xBF => continue,
            0..=b' ' => 0,
            b'.' | b',' | b'\'' | b'`' | b'"' | b'-' | b'_' | b':' | b';' | b'~' | b'^' => 120,
            b'a'..=b'z' => 190,
            _ => 230,
        };
        if amount > 0 {
            draw(at, column, amount);
        }
        column += 1;
    }
}
