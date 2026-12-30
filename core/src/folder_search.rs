//! Finds a text in many files, and lists the lines that have it.
use std::ops::Range;
use std::path::{Path, PathBuf};

use memchr::memmem::Finder;
use memchr::memchr2;

/// How much of a line is listed: before the first match in it, and altogether. In letters.
const BEFORE: usize = 40;
const MOST: usize = 300;

/// What is looked for.
pub struct Query {
    needle: String,
    how: How,
    is_word: bool,
}

/// The fastest way that finds all.
enum How {
    Exact(Finder<'static>),
    /// Small and large letters are the same, and there are only those of ASCII.
    Ascii,
    /// The same with any letters. The needle has small ones.
    Small(Vec<char>),
}

/// A line with one or more matches.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Counted from 0.
    pub number: usize,
    /// Where the first match begins, in bytes from the start of the line.
    pub at: usize,
    /// The line without the space before it, or a part of it, and where the matches are in that.
    pub shown: String,
    pub marks: Vec<Range<usize>>,
}

/// What was found in one file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub lines: Vec<Line>,
    /// How many matches there are. A line can have several.
    pub count: usize,
}

impl Query {
    /// `None` if there is nothing to look for.
    pub fn new(needle: &str, has_case: bool, is_word: bool) -> Option<Query> {
        if needle.is_empty() {
            return None;
        }
        let how = if has_case || needle.to_lowercase() == needle.to_uppercase() {
            How::Exact(Finder::new(needle).into_owned())
        } else if needle.is_ascii() {
            How::Ascii
        } else {
            How::Small(needle.chars().flat_map(small).collect())
        };
        Some(Query { needle: needle.into(), how, is_word })
    }

    /// Where it is in a text, without those that begin inside another one.
    pub fn places<'a>(&'a self, text: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        let mut from = 0;
        std::iter::from_fn(move || {
            loop {
                let found = self.next(text, from)?;
                if !self.is_word || is_whole_word(text, &found) {
                    from = found.end;
                    return Some(found);
                }
                from = found.start + text[found.start..].chars().next().map_or(1, char::len_utf8);
            }
        })
    }

    fn next(&self, text: &str, mut from: usize) -> Option<Range<usize>> {
        let len = self.needle.len();
        match &self.how {
            How::Exact(finder) => {
                let start = from + finder.find(&text.as_bytes()[from..])?;
                Some(start..start + len)
            }
            How::Ascii => {
                let (text, needle) = (text.as_bytes(), self.needle.as_bytes());
                let first = [needle[0].to_ascii_lowercase(), needle[0].to_ascii_uppercase()];
                loop {
                    let start = from + memchr2(first[0], first[1], text.get(from..)?)?;
                    if text.get(start..start + len)?.eq_ignore_ascii_case(needle) {
                        return Some(start..start + len);
                    }
                    from = start + 1;
                }
            }
            How::Small(needle) => text[from..].char_indices().find_map(|(at, _)| {
                let start = from + at;
                Some(start..start + len_of(&text[start..], needle)?)
            }),
        }
    }

    /// The lines with matches, for no more than `most` of these.
    pub fn lines(&self, text: &str, most: usize) -> Found {
        let bytes = text.as_bytes();
        let is_break = |at: usize| {
            bytes[at] == b'\n' || bytes[at] == b'\r' && bytes.get(at + 1) != Some(&b'\n')
        };
        let mut found = Found::default();
        // The line that is looked at: its number, where it starts, and how far its end was looked for.
        let (mut number, mut start, mut looked) = (0, 0, 0);
        let mut last: Option<(usize, Vec<Range<usize>>)> = None;
        for place in self.places(text).take(most) {
            let mut is_next = false;
            for at in memchr::memchr2_iter(b'\n', b'\r', &bytes[looked..place.start]) {
                let at = looked + at;
                if is_break(at) {
                    (number, start, is_next) = (number + 1, at + 1, true);
                }
            }
            looked = place.start;
            found.count += 1;
            match &mut last {
                Some((_, places)) if !is_next => places.push(place),
                _ => {
                    if let Some((before, places)) = last.take() {
                        found.lines.push(line(text, before, &places));
                    }
                    last = Some((number, vec![place]));
                }
            }
            debug_assert!(start <= looked);
        }
        if let Some((number, places)) = last {
            found.lines.push(line(text, number, &places));
        }
        found
    }
}

/// Greek has another small letter at the end of a word, for the same large one.
fn small(letter: char) -> impl Iterator<Item = char> {
    letter.to_lowercase().map(|small| if small == 'ς' { 'σ' } else { small })
}

/// How long the start of a text is that is the same as the needle in small letters.
fn len_of(text: &str, needle: &[char]) -> Option<usize> {
    let mut left = needle;
    for (at, letter) in text.char_indices() {
        if left.is_empty() {
            return Some(at);
        }
        for small in small(letter) {
            left = left.strip_prefix(&[small])?;
        }
    }
    left.is_empty().then_some(text.len())
}

/// The kinds of letters, as the editor has them.
#[derive(PartialEq)]
enum Class {
    Space,
    Word,
    Other,
}

fn class(letter: char) -> Class {
    match letter {
        _ if letter.is_whitespace() || letter.is_control() => Class::Space,
        '_' => Class::Word,
        _ if letter.is_alphanumeric() => Class::Word,
        // Marks above and below letters.
        '\u{20D0}'..='\u{20FF}' | '\u{302A}'..='\u{302F}' | '\u{FE00}'..='\u{FE0F}' => Class::Word,
        // Signs of Latin, punctuation, money, arrows, lines, mathematics and pictures. What is left are mostly marks.
        '\0'..='\u{BF}' | '×' | '÷' | '\u{2000}'..='\u{2BFF}' | '\u{2E00}'..='\u{303F}' => Class::Other,
        '\u{FE10}'..='\u{FE1F}' | '\u{FE30}'..='\u{FF65}' | '\u{FFE0}'..='\u{FFFD}' => Class::Other,
        '\u{1F000}'..='\u{1FAFF}' => Class::Other,
        _ => Class::Word,
    }
}

fn is_whole_word(text: &str, place: &Range<usize>) -> bool {
    let is_edge = |outside: Option<char>, inside: Option<char>| {
        let inside = inside.map(class);
        inside != Some(Class::Space) && outside.map(class) != inside
    };
    let word = &text[place.clone()];
    is_edge(text[..place.start].chars().next_back(), word.chars().next())
        && is_edge(text[place.end..].chars().next(), word.chars().next_back())
}

/// What is listed of the line with these matches.
fn line(text: &str, number: usize, places: &[Range<usize>]) -> Line {
    let first = places[0].start;
    let start = text[..first].rfind(['\n', '\r']).map_or(0, |at| at + 1);
    let rest = &text[start..];
    let from = start + rest.len() - rest.trim_start_matches([' ', '\t']).len();
    let from = from.min(first);
    let near = text[from..first].char_indices().rev().nth(BEFORE - 1).map_or(from, |(at, _)| from + at);
    // A few letters less aren't worth it.
    let (from, mut shown) = if near > from + 8 { (near, String::from("…")) } else { (from, String::new()) };
    let ahead = shown.len();
    let is_end = |letter: char| letter == '\n' || letter == '\r';
    // Each stays as long as it is, so that the places fit.
    let letters = text[from..].chars().take_while(|letter| !is_end(*letter)).take(MOST);
    shown.extend(letters.map(|letter| if letter.is_ascii_control() { ' ' } else { letter }));
    let to = from + shown.len() - ahead;
    let marks = places.iter().filter(|place| place.end <= to);
    let marks = marks.map(|place| place.start - from + ahead..place.end - from + ahead).collect();
    Line { number, at: first - start, shown, marks }
}

/// A file with matches.
pub struct File {
    pub path: PathBuf,
    pub lines: Vec<Line>,
    pub count: usize,
    /// Whether its lines are listed.
    pub is_open: bool,
}

/// A row of the list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row {
    File(usize),
    Line { file: usize, line: usize },
    /// Nothing, between the lines of a file and the next file.
    Gap,
}

/// Where a line is in the list, or would be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Near {
    Row(usize),
    /// It isn't there, and this row comes after it.
    Before(usize),
}

fn digits(number: usize) -> usize {
    number.checked_ilog10().unwrap_or(0) as usize + 1
}

/// What was found in all files.
#[derive(Default)]
pub struct Results {
    files: Vec<File>,
    rows: Vec<Row>,
    /// How many digits the longest line number has.
    digits: usize,
    /// Whether there are more than were looked for.
    pub is_cut: bool,
}

impl Results {
    pub fn files(&self) -> &[File] {
        &self.files
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn digits(&self) -> usize {
        self.digits
    }

    pub fn matches(&self) -> usize {
        self.files.iter().map(|file| file.count).sum()
    }

    /// Adds a file after the others, if something was found in it.
    pub fn add(&mut self, path: PathBuf, found: Found) {
        if found.lines.is_empty() {
            return;
        }
        let Found { lines, count } = found;
        self.files.push(File { path, lines, count, is_open: true });
        self.list(self.files.len() - 1);
    }

    /// Adds the rows of a file to the list.
    fn list(&mut self, file: usize) {
        if file > 0 && self.files[file - 1].is_open {
            self.rows.push(Row::Gap);
        }
        self.rows.push(Row::File(file));
        let File { lines, is_open, .. } = &self.files[file];
        self.digits = self.digits.max(lines.last().map_or(0, |line| digits(line.number + 1)));
        if *is_open {
            self.rows.extend((0..lines.len()).map(|line| Row::Line { file, line }));
        }
    }

    fn list_all(&mut self) {
        self.rows.clear();
        self.digits = 0;
        (0..self.files.len()).for_each(|file| self.list(file));
    }

    /// Lists the lines of a file, or only the file.
    pub fn set_open(&mut self, file: usize, is_open: bool) {
        self.files[file].is_open = is_open;
        self.list_all();
    }

    pub fn file_at(&self, path: &Path) -> Option<usize> {
        // Windows doesn't tell small letters from large ones.
        let small = |path: &Path| path.to_string_lossy().to_lowercase();
        let wanted = small(path);
        self.files.iter().position(|file| small(&file.path) == wanted)
    }

    /// The text of a file is another one now.
    pub fn update(&mut self, path: &Path, found: Found) {
        let Some(file) = self.file_at(path) else { return self.add(path.into(), found) };
        if found.lines.is_empty() {
            self.files.remove(file);
        } else {
            (self.files[file].lines, self.files[file].count) = (found.lines, found.count);
        }
        self.list_all();
    }

    /// The row with a line of a file, or the one of the file if that isn't listed.
    pub fn position(&self, path: &Path, number: Option<usize>) -> Option<usize> {
        let file = self.file_at(path)?;
        let head = self.rows.iter().position(|row| *row == Row::File(file))?;
        let File { lines, is_open, .. } = &self.files[file];
        let line = lines.iter().position(|line| Some(line.number) == number).filter(|_| *is_open);
        Some(head + line.map_or(0, |line| line + 1))
    }

    /// The row with the next or previous line from a row. After the last one comes the first.
    pub fn neighbour(&self, row: Option<usize>, down: bool) -> Option<usize> {
        let count = self.rows.len();
        let from = row.unwrap_or(if down { count.saturating_sub(1) } else { 0 });
        let step = |step: usize| if down { (from + step) % count } else { (from + count - step) % count };
        (1..=count).map(step).find(|row| matches!(self.rows[*row], Row::Line { .. }))
    }

    /// This row, or the last one if there are less. Instead of a gap, it is the row after or before that.
    pub fn beside_gap(&self, row: usize, down: bool) -> usize {
        let row = row.min(self.rows.len().saturating_sub(1));
        // Neither the first row nor the last one is a gap.
        match self.rows.get(row) {
            Some(Row::Gap) if down => row + 1,
            Some(Row::Gap) => row - 1,
            _ => row,
        }
    }

    /// Where a line of a file is, which may have no match any more. `None` without the file.
    pub fn near(&self, path: &Path, number: usize) -> Option<Near> {
        let head = self.position(path, None)?;
        let File { lines, is_open, .. } = &self.files[self.file_at(path)?];
        if !is_open {
            return Some(Near::Row(head));
        }
        let before = lines.partition_point(|line| line.number < number);
        let is_there = lines.get(before).is_some_and(|line| line.number == number);
        let row = head + 1 + before;
        Some(if is_there { Near::Row(row) } else { Near::Before(row) })
    }

    /// The first line from a row on. After the last one comes the first.
    pub fn after(&self, row: usize) -> Option<usize> {
        self.neighbour(row.min(self.rows.len()).checked_sub(1), true)
    }

    /// The last line above a row. Before the first one comes the last.
    pub fn before(&self, row: usize) -> Option<usize> {
        self.neighbour(Some(row.min(self.rows.len())), false)
    }

    pub fn summary(&self) -> String {
        let (matches, files) = (self.matches(), self.files.len());
        let name = |count: usize, one: &str, more: &str| {
            format!("{} {}", with_commas(count), if count == 1 { one } else { more })
        };
        let files = name(files, "file", "files");
        match name(matches, "match", "matches") {
            _ if matches == 0 => "No matches".into(),
            matches if self.is_cut => format!("The first {matches}, in {files}"),
            matches => format!("{matches} in {files}"),
        }
    }
}

fn with_commas(number: usize) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    text
}
