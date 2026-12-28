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
    fn most(&self) -> usize {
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

    /// What is first on the screen after the box was dragged to a row.
    pub fn first_for_box(&self, row: f32) -> usize {
        let travel = self.travel();
        if travel == 0 {
            return 0;
        }
        self.limit(row as f64 / travel as f64 * self.most() as f64)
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

    /// What is first on the screen after the thin bar was dragged to `at`.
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

/// Part `index` of a line with `len` bytes that takes `count` lines on the screen.
pub fn part(len: usize, count: usize, index: usize) -> Range<usize> {
    let count = count.max(1);
    let at = |index: usize| len * index.min(count) / count;
    at(index)..at(index + 1)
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
