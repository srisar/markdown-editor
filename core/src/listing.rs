//! Typing in the code blocks of the preview.
//!
//! What is typed in code is code, so nothing is ever escaped. Each line of it starts with what the
//! list or quote around it needs, and the marks around the block are longer than any in it.
use std::ops::Range;

use crate::edit::Change;
use crate::flow::{Page, Point, blank_out, quote_len};
use crate::model::{Block, CodeLine, Container, Kind, Marker, parse_with};
use crate::typing::tighten;

const BLANK: [char; 2] = [' ', '\t'];

/// A code block with marks around it. In the preview, a long one is several blocks.
pub struct Listing<'a> {
    source: &'a str,
    blocks: &'a [Block],
    eol: &'a str,
    parts: Range<usize>,
    /// The mark that it starts with, such as three backticks.
    mark: char,
    marks: Range<usize>,
    /// The end of the line with the first mark and the language.
    open: usize,
    /// What its lines start with.
    lead: String,
    /// The marks that end it.
    close: Option<Range<usize>>,
}

/// A line of the code.
struct Line<'a> {
    text: &'a str,
    /// Where its letters are in the source, and how many spaces before them aren't there.
    at: usize,
    extra: usize,
    /// How much of its text is before the place that was asked for.
    column: usize,
}

/// How many marks a line has, if it would end a block.
fn closing(line: &str, mark: char) -> usize {
    let text = line.trim_start_matches(BLANK);
    let rest = text.trim_start_matches(mark);
    // Further to the right it is code. How wide a tab is depends on where the block is.
    let is_far = line.starts_with("    ");
    if is_far || !rest.trim_matches(BLANK).is_empty() { 0 } else { text.len() - rest.len() }
}

/// What other lines need, from what the first line has before a block. `is_note` is for a block in a
/// footnote that isn't in a list. The footnote can start with a few spaces that mean nothing.
fn lead(first: &str, is_note: bool) -> String {
    let mut out = String::new();
    let mut rest = first;
    let mut after_note = false;
    // However long the mark of a footnote is, its other lines start with four spaces.
    while let Some((before, label)) = rest.split_once("[^")
        && let Some((_, after)) = label.split_once("]:")
    {
        // A footnote right after another one ends that one.
        if !(after_note && before.trim_matches(BLANK).is_empty()) {
            out += &blank_out(before);
            if is_note {
                out.truncate(quote_len(&out));
            }
            out += if out.ends_with('>') { "     " } else { "    " };
        }
        after_note = true;
        rest = after.trim_start_matches(BLANK);
    }
    out += &blank_out(rest);
    if out.ends_with('>') {
        // Otherwise a space at the start of the code would be taken for this one.
        out.push(' ');
    }
    out
}

/// Whether a block is code that can be edited.
pub fn is_code(block: &Block) -> bool {
    matches!(block.kind, Kind::Code { lines: Some(_), .. })
}

impl<'a> Listing<'a> {
    /// The listing that a block is part of, if it can be edited.
    pub fn new(source: &'a str, blocks: &'a [Block], block: usize, eol: &'a str) -> Option<Listing<'a>> {
        blocks.get(block).filter(|block| is_code(block))?;
        let starts = |index: &usize| matches!(blocks[*index].kind, Kind::Code { first: true, .. });
        let ends = |index: &usize| matches!(blocks[*index].kind, Kind::Code { last: true, .. });
        let first = (0..=block).rev().find(starts)?;
        let last = (block..blocks.len()).find(ends)?;
        let (start, end) = (blocks[first].src.start, blocks[last].src.end);
        let whole = source.get(start..end)?;
        let mark = whole.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let marks = start..start + whole.len() - whole.trim_start_matches(mark).len();
        let open = source[start..].find(['\n', '\r']).map_or(source.len(), |at| start + at);
        let before = source[..start].rfind(['\n', '\r']).map_or(0, |at| at + 1);
        let around = &blocks[first].containers;
        let note = |container: &Container| matches!(container, Container::Item { marker: Some(Marker::Footnote(_)) });
        let is_note =
            around.iter().position(note).is_some_and(|at| at == 0 || matches!(around[at - 1], Container::Quote(_)));
        let mut listing = Listing {
            source,
            blocks,
            eol,
            parts: first..last + 1,
            mark,
            marks,
            open,
            lead: lead(&source[before..start], is_note),
            close: None,
        };
        let tail = listing.to_source(listing.end());
        let text = source.get(tail..end)?;
        let from = text.find(mark).filter(|at| text[..*at].contains(['\n', '\r']));
        listing.close = from.map(|from| tail + from..tail + text.trim_end().len());
        Some(listing)
    }

    /// Whether it has marks at its end. If not, it goes on until the end of what it is in.
    pub fn is_closed(&self) -> bool {
        self.close.is_some()
    }

    /// The blocks that it is shown as.
    pub fn blocks(&self) -> Range<usize> {
        self.parts.clone()
    }

    fn part(&self, block: usize) -> (&'a str, &'a [CodeLine]) {
        match &self.blocks[block].kind {
            Kind::Code { text, lines: Some(lines), .. } => (text, lines),
            _ => ("", &[]),
        }
    }

    /// Whether the source has no line between the marks yet.
    fn has_no_line(&self) -> bool {
        self.part(self.parts.start).1.is_empty()
    }

    /// The line with a place. There has to be one.
    fn line(&self, at: Point) -> Line<'a> {
        let (text, lines) = self.part(at.block);
        let offset = at.offset.min(text.len());
        let start = text[..offset].rfind('\n').map_or(0, |at| at + 1);
        let end = text[offset..].find('\n').map_or(text.len(), |at| offset + at);
        let line = lines[text[..start].matches('\n').count()];
        Line {
            text: &text[start..end],
            at: self.blocks[at.block].src.start + line.at,
            extra: line.extra,
            column: offset - start,
        }
    }

    pub fn to_source(&self, at: Point) -> usize {
        if self.has_no_line() {
            return self.open;
        }
        let line = self.line(at);
        line.at + line.column.saturating_sub(line.extra)
    }

    /// The place in the code that is nearest to a byte of the source.
    pub fn find(&self, byte: usize) -> Point {
        let is_before = |block: &usize| self.blocks[*block].src.start <= byte;
        let block = self.parts.clone().rev().find(is_before).unwrap_or(self.parts.start);
        let (text, lines) = self.part(block);
        let at = byte.saturating_sub(self.blocks[block].src.start);
        let Some(index) = lines.partition_point(|line| line.at <= at).checked_sub(1) else {
            return Point { block, offset: 0 };
        };
        let mut start = 0;
        for line in text.split('\n').take(index) {
            start += line.len() + 1;
        }
        let len = text[start..].find('\n').unwrap_or(text.len() - start);
        let mut offset = start + (at - lines[index].at + lines[index].extra).min(len);
        while !text.is_char_boundary(offset) {
            offset -= 1;
        }
        Point { block, offset }
    }

    pub fn end(&self) -> Point {
        let block = self.parts.end - 1;
        Point { block, offset: self.part(block).0.len() }
    }

    /// All of the code.
    pub fn text(&self) -> String {
        self.parts.clone().map(|block| self.part(block).0).collect::<Vec<_>>().join("\n")
    }

    /// Where the language is written, or would be.
    fn name(&self) -> Range<usize> {
        let info = &self.source[self.marks.end..self.open];
        let start = self.marks.end + info.len() - info.trim_start_matches(BLANK).len();
        let len = self.source[start..self.open].find([' ', '\t', ',', '{']).unwrap_or(self.open - start);
        start..start + len
    }

    pub fn language(&self) -> &'a str {
        &self.source[self.name()]
    }

    fn line_start(&self, at: usize) -> usize {
        self.source[..at].rfind(['\n', '\r']).map_or(0, |at| at + 1)
    }

    fn line_end(&self, at: usize) -> usize {
        self.source[at..].find(['\n', '\r']).map_or(self.source.len(), |end| at + end)
    }

    /// Puts `new` in place of a selection.
    pub fn replace(&self, from: Point, to: Point, new: &str) -> Change {
        let new = new.replace("\r\n", "\n").replace('\r', "\n");
        self.change(from, to, &new, new.len()..new.len())
    }

    /// The same, with a selection in `new` afterwards.
    fn change(&self, from: Point, to: Point, new: &str, select: Range<usize>) -> Change {
        let (from, to) = (from.min(to), from.max(to));
        let nothing = Line { text: "", at: self.open, extra: 0, column: 0 };
        let has_no_line = self.has_no_line();
        let (first, last) = if has_no_line { (nothing, None) } else { (self.line(from), Some(self.line(to))) };
        let (before, after) = (&first.text[..first.column], last.as_ref().map_or("", |last| &last.text[last.column..]));

        let mut text = String::new();
        let mut range = self.to_source(from)..self.to_source(to);
        if has_no_line {
            if new.is_empty() {
                return Change { range, text, select: self.open..self.open };
            }
            text = format!("{}{}", self.eol, self.lead);
        } else if first.column <= first.extra {
            let start = self.line_start(first.at);
            let line = new.split('\n').next().unwrap_or("");
            let line = if line.len() == new.len() { format!("{line}{after}") } else { line.to_string() };
            // Its own start can be shorter, which is only right for what the line has now.
            let is_needed = first.extra > 0 || first.text.is_empty() || line.starts_with(BLANK);
            if is_needed && self.source[start..first.at] != self.lead {
                range.start = start;
                text = format!("{}{before}", self.lead);
            }
        }
        let mut places = [0; 2];
        let mut at = 0;
        let count = new.split('\n').count();
        for (index, line) in new.split('\n').enumerate() {
            if index > 0 {
                text += self.eol;
                let is_empty = line.is_empty() && index + 1 < count;
                text += if is_empty && !(at..=at).contains(&select.start) { self.lead.trim_end() } else { &self.lead };
            }
            for (place, wanted) in places.iter_mut().zip([select.start, select.end]) {
                if (at..=at + line.len()).contains(&wanted) {
                    *place = text.len() + wanted - at;
                }
            }
            text += line;
            at += line.len() + 1;
        }
        if let Some(last) = &last {
            // The spaces that aren't in the source have to be now.
            text.extend(std::iter::repeat_n(' ', last.extra.saturating_sub(last.column)));
        }
        let now = format!("{before}{new}{after}");
        let end = now.rsplit('\n').next().unwrap_or("");
        if self.line_end(range.end) == self.source.len() && end.trim_matches(BLANK).is_empty() {
            // At the end of the document, an empty line is only a line if something ends it.
            text += &self.source[range.end..];
            range.end = self.source.len();
            text += self.eol;
        }
        // Lines that would end the block, if its marks stayed as they are.
        let most = now.split('\n').map(|line| closing(line, self.mark)).max().unwrap_or(0);
        if most >= self.marks.len() {
            let marks = self.mark.to_string().repeat(most + 1);
            let above = format!("{marks}{}", &self.source[self.marks.end..range.start]);
            places = places.map(|place| place + above.len());
            text = above + &text;
            if let Some(close) = &self.close {
                text += &self.source[range.end..close.start];
                text += &marks;
                range.end = close.end;
            }
            range.start = self.marks.start;
        }
        let select = range.start + places[0]..range.start + places[1];
        tighten(self.source, Change { range, text, select })
    }

    /// A new line, indented like the one that it is made from.
    pub fn enter(&self, from: Point, to: Point) -> Change {
        let from = from.min(to);
        let indent = if self.has_no_line() {
            ""
        } else {
            let line = self.line(from);
            let before = &line.text[..line.column];
            &before[..before.len() - before.trim_start_matches(BLANK).len()]
        };
        self.replace(from, to.max(from), &format!("\n{indent}"))
    }

    /// Moves lines to the right or left. Without a selection, a tab is put in at the caret.
    pub fn indent(&self, from: Point, to: Point, width: usize, inward: bool) -> Change {
        let width = width.max(1);
        let (from, to) = (from.min(to), from.max(to));
        if self.has_no_line() {
            return self.replace(from, to, if inward { " ".repeat(width) } else { String::new() }.as_str());
        }
        let (first, last) = (self.line(from), self.line(to));
        if inward && from == to {
            let columns = first.text[..first.column].chars().fold(0, |column, c| match c {
                '\t' => (column / width + 1) * width,
                _ => column + 1,
            });
            return self.replace(from, to, &" ".repeat(width - columns % width));
        }
        // From the start of the first line to the end of the last one.
        let start = Point { offset: from.offset - first.column, ..from };
        let end = Point { offset: to.offset - last.column + last.text.len(), ..to };
        let whole = self.between(start, end);
        let selected = first.column..whole.len() - (last.text.len() - last.column);
        let (mut new, mut select, mut at) = (String::new(), selected.clone(), 0);
        for line in whole.split('\n') {
            if at > 0 {
                new.push('\n');
            }
            // A selection up to the start of a line doesn't have that line in it.
            let is_in = at < selected.end || at == 0;
            let here = new.len();
            let moved = |place: usize, by: isize| {
                if place < at || place > at + line.len() {
                    return None;
                }
                let column = (place - at) as isize;
                Some(here + if column == 0 && by > 0 { 0 } else { (column + by).max(0) as usize })
            };
            let (text, by) = if !is_in || (inward && line.is_empty()) {
                (line.to_string(), 0)
            } else if inward {
                (format!("{}{line}", " ".repeat(width)), width as isize)
            } else {
                let spaces = line.len() - line.trim_start_matches(' ').len();
                let less = if line.starts_with('\t') { 1 } else { spaces.min(width) };
                (line[less..].to_string(), -(less as isize))
            };
            select.start = moved(selected.start, by).unwrap_or(select.start);
            select.end = moved(selected.end, by).unwrap_or(select.end);
            new += &text;
            at += line.len() + 1;
        }
        self.change(start, end, &new, select)
    }

    /// The code between two places.
    fn between(&self, from: Point, to: Point) -> String {
        let part = |block: usize| {
            let text = self.part(block).0;
            let start = if block == from.block { from.offset } else { 0 };
            &text[start..if block == to.block { to.offset } else { text.len() }]
        };
        (from.block..=to.block).map(part).collect::<Vec<_>>().join("\n")
    }

    /// Another language, or none. `caret` is where the caret is in the source.
    pub fn set_language(&self, name: &str, caret: usize) -> Change {
        let name: String = name.chars().filter(|c| !c.is_whitespace() && !matches!(c, '`' | ',' | '{')).collect();
        // More marks would make the ones above the code longer than the ones below.
        let name = name.trim_start_matches(self.mark);
        let mut range = self.name();
        if name.is_empty() {
            // What comes after it would be the language.
            range = self.marks.end..self.open;
        }
        let caret = if caret >= range.end { caret + name.len() - range.len() } else { caret.min(range.start) };
        Change { range, text: name.to_string(), select: caret..caret }
    }

    /// What a paragraph starts with in the place of this block.
    fn outer(&self) -> String {
        let mut outer = self.lead.clone();
        if !matches!(self.blocks[self.parts.start].containers.last(), Some(Container::Item { .. })) {
            // The marks can have a few spaces before them that mean nothing.
            outer.truncate(quote_len(&outer));
        }
        if outer.ends_with('>') {
            outer.push(' ');
        }
        outer
    }

    fn page(&self) -> Page<'a> {
        Page { source: self.source, blocks: self.blocks, syntax: Default::default(), eol: self.eol }
    }

    /// Starts a paragraph below the block.
    pub fn leave(&self) -> Change {
        let (outer, eol) = (self.outer(), self.eol);
        let mut text = String::new();
        let at = match &self.close {
            // It can have spaces after it.
            Some(close) => self.line_end(close.end),
            None => {
                text = format!("{eol}{}{}", self.lead, &self.source[self.marks.clone()]);
                self.to_source(self.end())
            }
        };
        text += &format!("{eol}{}{eol}{outer}", outer.trim_end());
        let caret = at + text.len();
        // One that isn't closed can end with the quote around it.
        if self.page().touches_below(at) {
            text += &format!("{eol}{}", outer.trim_end());
        }
        Change { range: at..at, text, select: caret..caret }
    }

    /// Everything from the first mark to the last.
    fn all(&self) -> Range<usize> {
        let end = self.close.as_ref().map_or_else(|| self.to_source(self.end()), |close| self.line_end(close.end));
        self.marks.start..end
    }

    /// Puts text in the place of the block, apart from what is around it.
    fn becomes(&self, text: &str, caret: usize) -> Change {
        let (all, outer) = (self.all(), self.outer());
        // The mark of an item can be alone on the line above, and has to stay next to its text.
        let is_first =
            matches!(self.blocks[self.parts.start].containers.last(), Some(Container::Item { marker: Some(_) }));
        let (start, above) = if is_first { (all.start, String::new()) } else { self.page().apart(all.start, &outer) };
        let below = if self.page().touches_below(all.end) {
            format!("{}{}", self.eol, outer.trim_end())
        } else {
            String::new()
        };
        let caret = start + above.len() + caret;
        Change { range: start..all.end, text: format!("{above}{text}{below}"), select: caret..caret }
    }

    /// Takes an empty block away, which leaves an empty paragraph.
    pub fn remove(&self) -> Change {
        self.becomes("", 0)
    }

    /// Only the code, as markdown.
    pub fn unwrap(&self, at: Point) -> Change {
        let first = Point { block: self.parts.start, offset: 0 };
        let outer = self.outer();
        let start = |line: &str| format!("{}{}", self.eol, if line.is_empty() { outer.trim_end() } else { &outer });
        let write = |text: &str| {
            let mut out = String::new();
            for (index, line) in text.split('\n').enumerate() {
                if index > 0 {
                    out += &start(line);
                }
                out += line;
            }
            out
        };
        let (mut text, mut caret) = (self.text(), self.between(first, at).len());
        // Marks in the code that have no end would turn everything below into code.
        while let Some(marks) = open_marks(&text) {
            text.insert(marks, '\\');
            caret += (caret > marks) as usize;
        }
        self.becomes(&write(&text), write(&text[..caret]).len())
    }
}

impl Page<'_> {
    /// Makes a code block of a paragraph that is only the marks for one, with the caret at its end.
    /// `language` is for when none was typed.
    pub fn start_code(&self, at: Point, language: &str) -> Option<Change> {
        let block = &self.blocks[at.block];
        let Kind::Paragraph(rich) = &block.kind else { return None };
        let mark = rich.text.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let name = rich.text.trim_start_matches(mark);
        let marks = &rich.text[..rich.text.len() - name.len()];
        let name = name.trim();
        // What isn't shown as letters, such as a picture or a comment, would be lost.
        let range = self.text_range(at.block)?;
        let written = self.source.get(range.clone())?.replace('\\', "");
        if written.trim() != rich.text.trim().replace('\\', "") {
            return None;
        }
        if marks.len() < 3 || at.offset < rich.text.len() || name.contains(|c: char| c.is_whitespace() || c == '`') {
            return None;
        }
        let name = if name.is_empty() { language } else { name };
        let line = format!("{}{}", self.eol, self.lead_of(at.block));
        let above = format!("{marks}{name}{line}");
        let caret = range.start + above.len();
        let change = Change { range, text: format!("{above}{line}{marks}"), select: caret..caret };
        // Marks are not always marks, for example after the box of a task.
        let after = self.after(&change);
        let blocks = parse_with(&after, self.syntax).blocks;
        let block = blocks.iter().position(|block| is_code(block) && block.src.contains(&caret))?;
        Listing::new(&after, &blocks, block, self.eol)?.is_closed().then_some(change)
    }

    /// Takes an empty paragraph below a code block away. The caret goes to the end of the code.
    pub fn back_to_code(&self, block: usize) -> Option<Change> {
        let is_empty = matches!(&self.blocks[block].kind, Kind::Paragraph(rich) if rich.text.is_empty());
        let code = Listing::new(self.source, self.blocks, block.checked_sub(1)?, self.eol).filter(|_| is_empty)?;
        let start = code.all().end;
        let end = self.text_range(block)?.end;
        let between = self.source.get(start..end)?;
        if !between.chars().all(|c| c.is_whitespace() || c == '>') {
            return None;
        }
        let text = if end == self.source.len() { self.eol } else { "" };
        let caret = code.to_source(code.end());
        let change = Change { range: start..end, text: text.to_string(), select: caret..caret };
        // What is below could become part of code that has no marks at its end.
        let is_apart = || parse_with(&self.after(&change), self.syntax).blocks.len() + 1 == self.blocks.len();
        (code.is_closed() || is_apart()).then_some(change)
    }

    /// The source after a change.
    fn after(&self, change: &Change) -> String {
        let Range { start, end } = change.range;
        [&self.source[..start], &change.text, &self.source[end..]].concat()
    }

    /// Where the text of a paragraph is, to the end of its last line.
    fn text_range(&self, block: usize) -> Option<Range<usize>> {
        Some(self.target(block)?.all().start..self.end(block))
    }
}

/// Where the marks of a code block are that has none at its end.
fn open_marks(text: &str) -> Option<usize> {
    let blocks = parse_with(text, Default::default()).blocks;
    let last = Listing::new(text, &blocks, blocks.len().checked_sub(1)?, "\n")?;
    (!last.is_closed()).then_some(last.marks.start)
}

/// Finds the place in the code that a byte of the source belongs to.
pub(crate) fn find(source: &str, blocks: &[Block], block: usize, byte: usize) -> Option<Point> {
    let listing = Listing::new(source, blocks, block, "\n")?;
    // An item ends before its empty lines, also when they are lines of code.
    let end = blocks[listing.parts.end - 1].src.end.max(listing.to_source(listing.end()));
    let whole = blocks[listing.parts.start].src.start..=end;
    whole.contains(&byte).then(|| listing.find(byte))
}
