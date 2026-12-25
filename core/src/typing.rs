//! Typing in the text that the preview shows: paragraphs, headings and cells of tables.
//!
//! The preview shows text and the file holds markdown, so a place in one has to be found in the
//! other, and an edit must not leave marks behind that no longer mean anything, or turn text into
//! something else.
use std::ops::Range;

use crate::cells::clean;
use crate::edit::{Change, list_marker, toggle_mark};
use crate::model::{Block, Container, Kind, Rich, Syntax, open_place, parse_with};

/// A piece of text in the source.
pub struct Target<'a> {
    source: &'a str,
    /// Where its block starts.
    start: usize,
    /// Everything that can be edited.
    all: Range<usize>,
    rich: &'a Rich,
    frame: Frame,
    /// How many quotes it is in, which is how many `>` its lines can start with.
    quotes: usize,
    syntax: Syntax,
}

/// What is around the text, which decides what can be in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Frame {
    Cell,
    Paragraph,
    /// With a `#`, on one line.
    Heading,
    /// With a line below.
    Underlined,
}

impl<'a> Target<'a> {
    pub fn new(source: &'a str, block: &'a Block, row: usize, column: usize, syntax: Syntax) -> Option<Target<'a>> {
        let start = block.src.start;
        let (all, rich, frame) = match &block.kind {
            Kind::Table { rows, .. } => {
                let cell = rows.get(row)?.get(column)?;
                (start + cell.src.start..start + cell.src.end, &cell.rich, Frame::Cell)
            }
            Kind::Paragraph(rich) | Kind::Heading { text: rich, .. } => {
                if !rich.text.is_empty() && rich.pieces.is_empty() {
                    return None;
                }
                let is_heading = matches!(block.kind, Kind::Heading { .. });
                let (all, frame) = text_of(source, block, rich, is_heading)?;
                (all, rich, frame)
            }
            _ => return None,
        };
        source.get(all.clone())?;
        let quotes = quotes(block);
        Some(Target { source, start, all, rich, frame, quotes, syntax })
    }

    /// Everything between the pipes, or the whole text without the marks before and after it.
    pub fn all(&self) -> Range<usize> {
        self.all.clone()
    }

    /// The markdown there.
    pub fn raw(&self) -> &'a str {
        &self.source[self.all()]
    }

    /// The markdown without the spaces around it. In an empty cell, where typing starts.
    pub fn content(&self) -> Range<usize> {
        let all = self.all();
        let text = &self.source[all.clone()];
        let trimmed = text.trim_matches([' ', '\t']);
        if trimmed.is_empty() {
            let start = all.start + (self.frame == Frame::Cell && text.len() > 1) as usize;
            return start..start;
        }
        let start = all.start + (text.len() - text.trim_start_matches([' ', '\t']).len());
        start..start + trimmed.len()
    }

    /// The place in the source of a place in the text. Between two pieces there can be marks:
    /// `after` wants the place after the letter before them, otherwise it is before the next letter.
    pub fn to_source(&self, offset: usize, after: bool) -> usize {
        let pieces = &self.rich.pieces;
        let len = self.rich.text.len();
        if offset > len {
            return (self.content().end + offset - len).min(self.all().end);
        }
        let holds = |piece: &&crate::model::Piece| {
            if after { offset <= piece.text.end } else { offset < piece.text.end }
        };
        let piece = pieces.iter().find(holds).or(pieces.last());
        let Some(piece) = piece else { return self.content().start };
        self.start
            + if offset <= piece.text.start {
                piece.src.start
            } else if piece.exact {
                piece.src.start + (offset - piece.text.start).min(piece.src.len())
            } else {
                piece.src.end
            }
    }

    /// The place in the text of a place in the source.
    pub fn to_text(&self, byte: usize) -> usize {
        let len = self.rich.text.len();
        let end = self.content().end;
        if byte > end {
            return len + byte.min(self.all().end) - end;
        }
        let at = byte.saturating_sub(self.start);
        for piece in &self.rich.pieces {
            if at <= piece.src.start {
                return piece.text.start;
            }
            if at < piece.src.end {
                return if piece.exact { piece.text.start + at - piece.src.start } else { piece.text.end };
            }
        }
        len
    }

    /// Deletes part of the text, with the marks that are left without any.
    pub fn delete(&self, text: Range<usize>) -> Change {
        self.guard(self.remove(text))
    }

    /// Puts `new`, which is markdown, in place of a part of the source. It goes next to marks
    /// rather than inside them where they would stop working, as with a space after bold text.
    pub fn insert(&self, selection: Range<usize>, new: &str) -> Change {
        let (all, content) = (self.all(), self.content());
        let selection = selection.start.clamp(all.start, all.end)..selection.end.clamp(all.start, all.end);
        if selection.is_empty() && !content.is_empty() && selection.start <= content.start && new.trim().is_empty() {
            // Spaces before the text would do nothing.
            return Change { range: content.start..content.start, text: String::new(), select: content.start..content.start };
        }
        let before = &self.source[all.start..selection.start];
        if new == " " && selection.is_empty() && self.frame == Frame::Paragraph && is_mark(before) {
            // This is how a heading, a list or a quote is typed.
            let end = selection.end + 1;
            return Change { range: selection, text: new.into(), select: end..end };
        }
        self.guard(self.put(selection, new))
    }

    /// The markdown of the text before `from` and of the text after `to`, each with its own marks.
    pub fn halves(&self, from: usize, to: usize) -> (String, String) {
        let len = self.to_text(self.all.end).max(self.rich.text.len());
        let without = |text: Range<usize>| {
            if text.is_empty() { self.raw().to_string() } else { self.after(&self.remove(text)) }
        };
        let left = without(from.min(len)..len);
        let mut left = left.as_str();
        // Not with a line break at its end.
        while let Some((_, last)) = lines(left, self.quotes).split_last().map(|(last, rest)| (rest, *last))
            && !last.0.is_empty()
            && last.1.trim().is_empty()
        {
            left = left[..left.len() - last.0.len() - last.1.len()].trim_end_matches([' ', '\t']);
            left = left.strip_suffix('\\').unwrap_or(left);
        }
        let right = without(0..to.min(len));
        let right = lines(&right, self.quotes).into_iter().skip_while(|(_, body)| body.trim().is_empty());
        let right: String = right.enumerate().flat_map(|(index, (mark, body))| [if index == 0 { "" } else { mark }, body]).collect();
        (left.trim_matches([' ', '\t']).into(), right.trim_matches([' ', '\t']).into())
    }

    /// Replaces a part of the source, such as a link. Does nothing if that is not all in this cell.
    pub fn replace_source(&self, range: Range<usize>, new: &str) -> Change {
        let all = self.all();
        if range.start < all.start || range.end > all.end || range.start > range.end {
            let caret = self.content().end;
            return Change { select: caret..caret, range: caret..caret, text: String::new() };
        }
        let text = if self.frame == Frame::Cell { clean(new) } else { new.to_string() };
        let end = range.start + text.len();
        self.guard(Change { range, text, select: end..end })
    }

    /// Adds or removes marks around the selection, or around the word at the caret.
    pub fn toggle_mark(&self, selection: Range<usize>, mark: &str) -> Change {
        let all = self.all();
        let place = |at: usize| at.clamp(all.start, all.end) - all.start;
        let change = toggle_mark(self.raw(), place(selection.start)..place(selection.end), mark);
        let shift = |range: Range<usize>| range.start + all.start..range.end + all.start;
        self.guard(Change { range: shift(change.range), text: change.text, select: shift(change.select) })
    }

    fn guard(&self, change: Change) -> Change {
        if self.frame == Frame::Cell { self.guard_cell(change) } else { self.guard_text(change) }
    }

    /// Completes a change so that the text stays one paragraph or heading.
    fn guard_text(&self, change: Change) -> Change {
        let raw = self.after(&change);
        let shift = |at: usize| at.saturating_sub(self.all.start);
        let (text, select) = self.settle(&raw, shift(change.select.start)..shift(change.select.end));
        if text == raw {
            return change;
        }
        let select = select.start + self.all.start..select.end + self.all.start;
        tighten(self.source, Change { range: self.all(), text, select })
    }

    /// Makes markdown show as text in this place, without starting anything else.
    pub fn settle(&self, raw: &str, select: Range<usize>) -> (String, Range<usize>) {
        settle(raw, select, self.frame == Frame::Heading, self.quotes, self.syntax)
    }

    /// Completes a change so that the row keeps its cells. Pipes around a row can be left out, but
    /// not where a cell is empty or its text would mean something else at the start of a line. And
    /// a backslash must not touch the next pipe.
    fn guard_cell(&self, change: Change) -> Change {
        let all = self.all();
        let raw = self.after(&change);
        let text = raw.trim_matches([' ', '\t']);
        let opened = self.source[..all.start].ends_with('|');
        let closed = self.source[all.end..].starts_with('|');
        let open = match raw.chars().next() {
            _ if opened => "",
            _ if text.is_empty() => "|  ",
            Some(first) if first.is_alphabetic() => "",
            _ => "| ",
        };
        let close = match closed {
            true if raw.ends_with('\\') => " ",
            false if text.is_empty() || raw.ends_with('\\') => " |",
            _ => "",
        };
        if open.is_empty() && close.is_empty() {
            return change;
        }
        let select = change.select.start + open.len()..change.select.end + open.len();
        Change { range: all, text: format!("{open}{raw}{close}"), select }
    }

    fn remove(&self, text: Range<usize>) -> Change {
        let text = self.rich.snap(text.start, false)..self.rich.snap(text.end, true);
        let shown = &self.rich.text;
        let content = self.content();
        if text.start >= shown.len() || text.is_empty() {
            let range = self.to_source(text.start, true)..self.to_source(text.end, true);
            return Change { select: range.start..range.start, text: String::new(), range };
        }
        // The spaces after the text, if any of those are deleted too.
        let extra = text.end.saturating_sub(shown.len());
        let end = text.end - extra;
        let absolute = |at: usize| self.start + at;

        // Everything from the first letter to the last, with the marks around them.
        let mut range = content.clone();
        let mut gaps: Vec<&str> = Vec::new();
        let mut last = content.start;
        let mut inside = false;
        let mut left = 0;
        for piece in &self.rich.pieces {
            if piece.text.end <= text.start {
                last = absolute(piece.src.end);
                continue;
            }
            if piece.text.start >= end {
                break;
            }
            let from = text.start.saturating_sub(piece.text.start);
            if !inside {
                inside = true;
                range.start = if from == 0 { last } else { absolute(piece.src.start) + from };
                left = (from == 0) as usize;
            }
            if from == 0 {
                gaps.push(&self.source[last..absolute(piece.src.start)]);
            }
            last = absolute(piece.src.end);
            if end < piece.text.end {
                range.end = absolute(piece.src.start) + end - piece.text.start;
                last = range.end;
            }
        }
        let next = self.rich.pieces.iter().find(|piece| piece.text.end > end);
        match next {
            Some(piece) if piece.text.start >= end => {
                range.end = absolute(piece.src.start);
                gaps.push(&self.source[last..range.end]);
            }
            Some(_) => {}
            None => {
                gaps.push(&self.source[last..content.end]);
                range.end = content.end + extra;
            }
        }

        // Which marks belong together can't be told from the marks alone, so try, and keep what
        // leaves the right text.
        let wanted = self.shown(&self.source[self.all()]).filter(|now| now.trim() == shown.trim());
        let wanted = wanted.map(|_| format!("{}{}", &shown[..text.start], &shown[end..]));
        let mut first = None;
        for how in [Cancel::Equal, Cancel::Shorter, Cancel::Nothing] {
            let (text, caret) = join(&gaps, left, how);
            let caret = range.start + caret;
            let change = Change { range: range.clone(), text, select: caret..caret };
            let is_right = wanted.as_ref().is_none_or(|wanted| {
                self.shown(&self.after(&change)).is_some_and(|now| now.trim() == wanted.trim())
            });
            if is_right {
                return change;
            }
            first = first.or(Some(change));
        }
        let first = first.unwrap_or_default();
        wanted.and_then(|wanted| self.without_brackets(&first, &wanted)).unwrap_or(first)
    }

    /// An address in `<` and `>` can stop being one when it is changed. What is left would then
    /// show those, or be taken for HTML and vanish.
    fn without_brackets(&self, change: &Change, wanted: &str) -> Option<Change> {
        let all = self.all();
        let raw = self.raw();
        let start = raw[..change.range.start - all.start].rfind('<')? + all.start;
        let end = raw[change.range.end - all.start..].find('>')? + change.range.end;
        let text = format!("{}{}{}", &self.source[start + 1..change.range.start], change.text, &self.source[change.range.end..end]);
        let select = change.select.start - 1..change.select.end - 1;
        let change = Change { range: start..end + 1, text, select };
        (self.shown(&self.after(&change))?.trim() == wanted.trim()).then_some(change)
    }

    fn put(&self, selection: Range<usize>, new: &str) -> Change {
        if let Some(change) = self.replace(&selection, new) {
            return change;
        }
        let mut raw = self.source[self.all()].to_string();
        let start = self.all().start;
        let mut range = selection.clone();
        let mut caret = selection.start;
        let mut kept = String::new();
        if !selection.is_empty() {
            let change = self.remove(self.to_text(selection.start)..self.to_text(selection.end));
            raw = self.after(&change);
            (range, caret, kept) = (change.range, change.select.start, change.text);
        }
        let at = caret - start;
        let closers = raw[at..].len() - raw[at..].trim_start_matches(['*', '_', '~', '=', '^']).len();
        let openers = raw[..at].len() - raw[..at].trim_end_matches(['*', '_', '~', '=', '^']).len();
        let mut place = at;
        let marks = new.contains(['*', '_', '~', '=', '^', '`', '[', ']', '(', ')', '<', '>', '$', '\\', '&']);
        if !marks && (closers > 0 || openers > 0) {
            let (whole, before) = self.whole(&raw);
            let block = parse_with(&whole, self.syntax).blocks.into_iter().next();
            if let Some(target) = block.as_ref().and_then(|block| Target::new(&whole, block, 0, 0, self.syntax)) {
                let shown = &target.rich.text;
                let offset = target.to_text(at + before).min(shown.len());
                let wanted = format!("{}{new}{}", &shown[..offset], &shown[offset..]);
                let is_right = |place: &usize| {
                    let raw = format!("{}{new}{}", &raw[..*place], &raw[*place..]);
                    self.shown(&raw).is_some_and(|now| now.trim() == wanted.trim())
                };
                place = [at, at + closers, at - openers].into_iter().find(is_right).unwrap_or(at);
            }
        }
        if selection.is_empty() {
            let (at, end) = (start + place, start + place + new.len());
            let change = Change { range: at..at, text: new.into(), select: end..end };
            // Inside an address, where most letters are fine but a space is not.
            let inside = self.source[..at].rfind('<').is_some_and(|open| !self.source[open..at].contains('>'));
            if inside && !marks {
                let shown = &self.rich.text;
                let offset = self.to_text(at).min(shown.len());
                let wanted = format!("{}{new}{}", &shown[..offset], &shown[offset..]);
                let is_right = self.shown(&self.after(&change)).is_some_and(|now| now.trim() == wanted.trim());
                if !is_right && let Some(change) = self.without_brackets(&change, &wanted) {
                    return change;
                }
            }
            return change;
        }
        // Next to the marks can be outside of what was replaced.
        let low = range.start.min(start + place);
        let high = (range.start + kept.len()).max(start + place) - start;
        let text = format!("{}{new}{}", &raw[low - start..place], &raw[place..high]);
        let grown = high + start - (range.start + kept.len());
        let end = start + place + new.len();
        Change { range: low..range.end + grown, text, select: end..end }
    }

    /// Replaces text that all has the same look, and gives that look to `new`.
    fn replace(&self, selection: &Range<usize>, new: &str) -> Option<Change> {
        let inside = selection.start.checked_sub(self.start)?..selection.end - self.start;
        let is_around = |piece: &&crate::model::Piece| {
            piece.exact && piece.src.start <= inside.start && inside.end <= piece.src.end
        };
        self.rich.pieces.iter().find(is_around).filter(|_| !selection.is_empty())?;
        let end = selection.start + new.len();
        let change = Change { range: selection.clone(), text: new.into(), select: end..end };
        let shown = &self.rich.text;
        let (from, to) = (self.to_text(selection.start), self.to_text(selection.end).min(shown.len()));
        let wanted = format!("{}{new}{}", &shown[..from], &shown[to..]);
        (self.shown(&self.after(&change))?.trim() == wanted.trim()).then_some(change)
    }

    /// The markdown between the pipes after a change.
    fn after(&self, change: &Change) -> String {
        let all = self.all();
        let (before, after) = (&self.source[all.start..change.range.start], &self.source[change.range.end..all.end]);
        format!("{before}{}{after}", change.text)
    }

    /// A document with this markdown in the same kind of place, and where it is in there.
    fn whole(&self, raw: &str) -> (String, usize) {
        match self.frame {
            Frame::Cell => (format!("|{raw}|\n|-|"), 1),
            Frame::Heading => (format!("# {raw}"), 2),
            _ => {
                let parts = lines(raw, self.quotes).into_iter().flat_map(|(mark, body)| [mark.replace('>', " "), body.to_string()]);
                (parts.collect(), 0)
            }
        }
    }

    /// The text that this markdown shows in this place.
    pub fn shown(&self, raw: &str) -> Option<String> {
        if self.frame != Frame::Cell {
            return text_shown(raw, self.frame == Frame::Heading, self.quotes, self.syntax);
        }
        let block = parse_with(&self.whole(raw).0, self.syntax).blocks.into_iter().next()?;
        let Kind::Table { mut rows, .. } = block.kind else { return None };
        (rows.first()?.len() == 1).then(|| rows.swap_remove(0).swap_remove(0).rich.text)
    }
}

/// The text of a paragraph or a heading in the source: everything but the marks that make it one.
fn text_of(source: &str, block: &Block, rich: &Rich, is_heading: bool) -> Option<(Range<usize>, Frame)> {
    let blank = [' ', '\t'];
    let line_end = |at: usize| source[at..].find(['\r', '\n']).map_or(source.len(), |end| at + end);
    let skip = |at: usize| at + source[at..].len() - source[at..].trim_start_matches(blank).len();
    let start = skip(block.src.start);
    source.get(block.src.clone())?;
    // Trailing spaces are not always part of the block.
    let last = source[start..block.src.end.max(start)].trim_end_matches(['\r', '\n']).len() + start;
    let pieces_end = rich.pieces.last().map_or(0, |piece| block.src.start + piece.src.end);
    if is_heading {
        let hashes = source[start..].len() - source[start..].trim_start_matches('#').len();
        let text = skip(start + hashes);
        if (1..=6).contains(&hashes) && (text > start + hashes || text == line_end(start)) {
            let end = line_end(text);
            let line = &source[text..end];
            // `#` at the end, after a space, belongs to the heading's marks.
            let open = line.trim_end_matches(blank).trim_end_matches('#');
            let is_closed = open.len() < line.trim_end_matches(blank).len();
            if is_closed && (open.is_empty() || open.ends_with(blank)) {
                return Some((text..text + open.len().saturating_sub(1), Frame::Heading));
            }
            return Some((text..end, Frame::Heading));
        }
        let line = source[start..last].rfind(['\r', '\n']).map_or(start, |at| at + start);
        let end = source[start..line].trim_end_matches(['\r', '\n']).len() + start;
        return Some((start..end.max(pieces_end), Frame::Underlined));
    }
    if rich.text.is_empty() && !block.src.is_empty() {
        // An empty item.
        let line = &source[start..line_end(start)];
        let mark = match list_marker(line) {
            Some((_, len)) => len,
            None if line.starts_with("[^") => line.find("]:").map_or(0, |end| end + 2),
            None => line.trim_end_matches(blank).len().min(line.trim_end_matches(blank).find(blank).unwrap_or(usize::MAX)),
        };
        let mark = if line.starts_with(blank) || line.is_empty() || !is_marker(line) { 0 } else { mark };
        let at = skip(start + mark);
        return Some((at..at, Frame::Paragraph));
    }
    let end = line_end(last);
    let end = if source[last..end].trim_matches(blank).is_empty() { end } else { last };
    Some((start.min(end)..end.max(pieces_end), Frame::Paragraph))
}

/// Whether a line starts with the mark of an item or a footnote.
fn is_marker(line: &str) -> bool {
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    line.starts_with(['-', '+', '*']) || line.starts_with("[^") || (digits > 0 && line[digits..].starts_with(['.', ')']))
}

/// Whether this makes a heading, a list or a quote when a space follows.
fn is_mark(text: &str) -> bool {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    matches!(text, "#" | "##" | "###" | "####" | "#####" | "######" | "-" | "+" | "*" | ">")
        || ((1..=9).contains(&digits) && matches!(&text[digits..], "." | ")"))
}

/// How many quotes a block is in.
pub(crate) fn quotes(block: &Block) -> usize {
    block.containers.iter().filter(|container| matches!(container, Container::Quote(_))).count()
}

/// The lines of a paragraph, each with the line break before it and what the line starts with.
pub(crate) fn lines(raw: &str, quotes: usize) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let (mut mark, mut at) = (0..0, 0);
    while let Some(found) = raw[at..].find(['\r', '\n']) {
        let end = at + found;
        out.push((&raw[mark], &raw[at..end]));
        let rest = raw[end..].strip_prefix('\r').unwrap_or(&raw[end..]);
        let rest = rest.strip_prefix('\n').unwrap_or(rest);
        let mut rest = rest.trim_start_matches([' ', '\t']);
        for _ in 0..quotes {
            rest = rest.strip_prefix('>').unwrap_or(rest).trim_start_matches([' ', '\t']);
        }
        at = raw.len() - rest.len();
        mark = end..at;
    }
    out.push((&raw[mark], &raw[at..]));
    out
}

/// The text that this markdown shows as a paragraph or heading, if it is just that.
pub(crate) fn text_shown(raw: &str, in_heading: bool, quotes: usize, syntax: Syntax) -> Option<String> {
    if raw.trim().is_empty() {
        return Some(String::new());
    }
    let whole = if in_heading {
        format!("# {raw}")
    } else {
        let parts = lines(raw, quotes);
        if parts.iter().any(|(_, body)| body.trim_start_matches([' ', '\t']).starts_with('>')) {
            // An empty quote shows nothing, but is one.
            return None;
        }
        let parts = parts.into_iter().enumerate();
        parts.map(|(index, (_, body))| if index == 0 { body.to_string() } else { format!("\n{body}") }).collect()
    };
    let mut blocks = parse_with(&whole, syntax).blocks;
    let block = blocks.pop().filter(|block| blocks.is_empty() && block.containers.is_empty())?;
    match block.kind {
        Kind::Paragraph(rich) if !in_heading && !rich.pieces.is_empty() => Some(rich.text),
        Kind::Heading { text, .. } if in_heading => Some(text.text),
        _ => None,
    }
}

/// See `Target::settle`.
pub(crate) fn settle(
    raw: &str, select: Range<usize>, in_heading: bool, quotes: usize, syntax: Syntax,
) -> (String, Range<usize>) {
    if raw.trim_matches([' ', '\t']).is_empty() {
        return (String::new(), 0..0);
    }
    let (text, select) = join_empty_lines(raw, select, quotes);
    if in_heading {
        // These would be taken for the end of the heading.
        let line = text.trim_end_matches([' ', '\t']);
        let open = line.trim_end_matches('#');
        let is_end = open.len() < line.len() && (open.is_empty() || open.ends_with([' ', '\t']));
        return if is_end { escape(&text, open.len(), select) } else { (text, select) };
    }
    let blank = text.len() - text.trim_start_matches([' ', '\t']).len();
    let (text, select) = if blank > 3 && blank < text.len() {
        // Four spaces would make it code.
        let less = |at: usize| at.saturating_sub(blank - 1);
        (text[blank - 1..].to_string(), less(select.start)..less(select.end))
    } else {
        (text, select)
    };
    let is_half = !text.contains([' ', '\n']) && !text.is_empty() && open_place(&text, 0) == Some(0);
    if is_half || text_shown(&text, false, quotes, syntax).is_some() {
        return (text, select);
    }
    let (mut text, mut select) = (text, select);
    // First the lines that are something else by themselves, then whatever else there is.
    for all in [false, true] {
        let count = lines(&text, quotes).len();
        for index in 0..count {
            let parts = lines(&text, quotes);
            let (_, body) = parts[index];
            let whole = if index == 0 { body.to_string() } else { format!("x\n{body}") };
            if body.trim().is_empty() || (!all && text_shown(&whole, false, 0, syntax).is_some()) {
                continue;
            }
            let start = body.as_ptr() as usize - text.as_ptr() as usize;
            let place = body.len() - body.trim_start_matches([' ', '\t']).len();
            let digits = body[place..].len() - body[place..].trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let place = place + digits;
            if body[place..].starts_with(|c: char| c.is_ascii_punctuation() && c != '\\') {
                (text, select) = escape(&text, start + place, select);
            }
            if text_shown(&text, false, quotes, syntax).is_some() {
                return (text, select);
            }
        }
    }
    (text, select)
}

/// Puts a backslash at `at`. The caret stays before it.
fn escape(text: &str, at: usize, select: Range<usize>) -> (String, Range<usize>) {
    let moved = |place: usize| place + (place > at) as usize;
    (format!("{}\\{}", &text[..at], &text[at..]), moved(select.start)..moved(select.end))
}

/// An empty line would end the paragraph, so the lines around it are joined. Only the last one can
/// stay empty, after a line break that is meant to be seen.
fn join_empty_lines(raw: &str, select: Range<usize>, quotes: usize) -> (String, Range<usize>) {
    let parts = lines(raw, quotes);
    let is_empty = |body: &str| body.trim_matches([' ', '\t']).is_empty();
    if parts.len() == 1 || !parts.iter().any(|(_, body)| is_empty(body)) {
        return (raw.to_string(), select);
    }
    // What makes the line break after a line one that is seen.
    let hard = |index: usize| {
        let (mark, body) = parts[index];
        if let (true, Some((next, _))) = (body.is_empty() && index > 0, parts.get(index + 1)) {
            // Its spaces were taken for the start of the line, unlike those of the next one.
            let more = mark.len().saturating_sub(next.len());
            return if more >= 2 && mark.ends_with("  ") { "  " } else { "" };
        }
        let rest = body.trim_end_matches(' ');
        let len = if body.len() - rest.len() >= 2 { body.len() - rest.len() } else { body.ends_with('\\') as usize };
        if index + 1 < parts.len() { &body[body.len() - len..] } else { "" }
    };
    let mut out = String::with_capacity(raw.len());
    let (mut start, mut end) = (0, 0);
    let mut empty = true;
    for (index, (mark, body)) in parts.iter().enumerate() {
        let text = &body[..body.len().saturating_sub(hard(index).len())];
        if index > 0 {
            let before = hard(index - 1);
            if empty {
                out.push_str(if out.is_empty() { " " } else if before.is_empty() { "" } else { "<br>" });
                empty = false;
            } else if before.is_empty() && (is_empty(text) || is_empty(parts[index - 1].1)) {
                out.push(' ');
            } else {
                out.push_str(before);
                out.push_str(if body.is_empty() { mark.strip_suffix(hard(index)).unwrap_or(mark) } else { mark });
                empty = true;
            }
        }
        let at = body.as_ptr() as usize - raw.as_ptr() as usize;
        let line = at - mark.trim_start_matches(['\r', '\n']).len();
        for (place, new) in [(select.start, &mut start), (select.end, &mut end)] {
            if place >= line {
                *new = out.len() + if is_empty(text) { 0 } else { place.saturating_sub(at).min(body.len()) };
            }
        }
        if !is_empty(text) {
            out.push_str(text);
            empty = false;
        }
    }
    let len = out.len();
    (out, start.min(len)..end.min(len))
}

/// Leaves out of a change what stays the same.
pub(crate) fn tighten(source: &str, change: Change) -> Change {
    let old = &source[change.range.clone()];
    let new = &change.text;
    let same = |(a, b): &(char, char)| a == b;
    let before: usize = old.chars().zip(new.chars()).take_while(same).map(|(c, _)| c.len_utf8()).sum();
    let rest = (old[before..].chars().rev()).zip(new[before..].chars().rev());
    let after: usize = rest.take_while(same).map(|(c, _)| c.len_utf8()).sum();
    let text = new[before..new.len() - after].to_string();
    Change { range: change.range.start + before..change.range.end - after, text, select: change.select }
}

#[derive(Clone, Copy, PartialEq)]
enum Cancel {
    /// `**` and `**`, but not `**` and `*`.
    Equal,
    /// Of `***` and `**`, `*` stays.
    Shorter,
    Nothing,
}

/// Joins the marks between deleted letters, without those that now enclose nothing. Also returns
/// where the caret goes: after what is left of the first `left` of them.
fn join(gaps: &[&str], left: usize, how: Cancel) -> (String, usize) {
    let mut out: Vec<(String, bool)> = Vec::new();
    for (index, gap) in gaps.iter().enumerate() {
        let mut rest = *gap;
        while !rest.is_empty() {
            let (mark, after) = rest.split_at(mark_len(rest));
            rest = after;
            let mut mark = mark.to_string();
            if how != Cancel::Nothing
                && let Some((open, _)) = out.last_mut()
            {
                let same = open.starts_with(&mark[..1]) && "*_~=^`$".contains(&mark[..1]);
                let encloses = (matches!(open.as_str(), "[" | "![") && mark.starts_with(']'))
                    || (open == "<" && mark == ">")
                    || (open.starts_with('<') && mark.starts_with("</") && !open.starts_with("</"));
                if encloses || (same && *open == mark) {
                    out.pop();
                    continue;
                }
                if same && how == Cancel::Shorter {
                    let less = open.len().min(mark.len());
                    open.truncate(open.len() - less);
                    mark.truncate(mark.len() - less);
                    if open.is_empty() {
                        out.pop();
                    }
                    if mark.is_empty() {
                        continue;
                    }
                }
            }
            out.push((mark, index < left));
        }
    }
    let caret = out.iter().filter(|(_, left)| *left).map(|(mark, _)| mark.len()).sum();
    (out.into_iter().map(|(mark, _)| mark).collect(), caret)
}

/// The length of the first mark: some of the same characters, an HTML tag, or a side of a link.
fn mark_len(marks: &str) -> usize {
    let first = marks.chars().next().unwrap_or(' ');
    match first {
        '*' | '_' | '~' | '=' | '^' | '`' | '$' => marks.len() - marks.trim_start_matches(first).len(),
        '<' => marks.find('>').map_or(marks.len(), |end| end + 1),
        '!' if marks.starts_with("![") => 2,
        ']' => {
            let close = match marks.as_bytes().get(1) {
                Some(b'(') => ')',
                Some(b'[') => ']',
                _ => return 1,
            };
            marks[1..].rfind(close).map_or(marks.len(), |end| end + 2)
        }
        first => first.len_utf8(),
    }
}
