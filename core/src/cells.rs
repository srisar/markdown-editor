//! Typing in the cells of a table, as the preview shows them.
//!
//! The preview shows text and the file holds markdown, so a place in one has to be found in the
//! other, and an edit must not leave marks behind that no longer mean anything.
use std::ops::Range;

use crate::edit::{Change, toggle_mark};
use crate::model::{Block, Cell, Kind, Syntax, block_at, parse_with};

/// A place in a table. `offset` is in bytes of the cell's text; what is beyond the end of the
/// text are spaces, which markdown leaves out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub block: usize,
    pub row: usize,
    pub column: usize,
    pub offset: usize,
}

/// A cell in the source.
pub struct Target<'a> {
    source: &'a str,
    /// Where its block starts.
    start: usize,
    cell: &'a Cell,
    syntax: Syntax,
}

/// Finds the cell that holds a byte of the source.
pub fn find(source: &str, blocks: &[Block], byte: usize, syntax: Syntax) -> Option<Place> {
    let (block, _) = block_at(blocks, byte)?;
    let Block { src, kind: Kind::Table { rows, .. }, .. } = &blocks[block] else { return None };
    let at = byte.checked_sub(src.start)?;
    let row = rows.partition_point(|row| row.first().is_some_and(|cell| cell.src.start <= at)).checked_sub(1)?;
    let column = rows[row].iter().position(|cell| !cell.missing && cell.src.start <= at && at <= cell.src.end)?;
    let offset = Target::new(source, &blocks[block], row, column, syntax)?.to_text(byte);
    Some(Place { block, row, column, offset })
}

/// Makes text from elsewhere fit in a cell, which can't have line breaks or bare pipes.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut breaks = false;
    for c in text.trim_end_matches(['\r', '\n']).chars() {
        // However many there are, line breaks become one space.
        if std::mem::replace(&mut breaks, matches!(c, '\r' | '\n')) && breaks {
            continue;
        }
        match c {
            '\r' | '\n' | '\t' => out.push(' '),
            '|' if !out.ends_with('\\') => out.push_str("\\|"),
            c => out.push(c),
        }
    }
    out
}

impl<'a> Target<'a> {
    pub fn new(source: &'a str, block: &'a Block, row: usize, column: usize, syntax: Syntax) -> Option<Target<'a>> {
        let Kind::Table { rows, .. } = &block.kind else { return None };
        let cell = rows.get(row)?.get(column)?;
        source.get(block.src.start + cell.src.start..block.src.start + cell.src.end)?;
        Some(Target { source, start: block.src.start, cell, syntax })
    }

    /// Everything between the pipes.
    pub fn all(&self) -> Range<usize> {
        self.start + self.cell.src.start..self.start + self.cell.src.end
    }

    /// The markdown between the pipes.
    pub fn raw(&self) -> &'a str {
        &self.source[self.all()]
    }

    /// The markdown without the spaces around it. In an empty cell, where typing starts.
    pub fn content(&self) -> Range<usize> {
        let all = self.all();
        let text = &self.source[all.clone()];
        let trimmed = text.trim_matches([' ', '\t']);
        if trimmed.is_empty() {
            let start = all.start + (text.len() > 1) as usize;
            return start..start;
        }
        let start = all.start + (text.len() - text.trim_start_matches([' ', '\t']).len());
        start..start + trimmed.len()
    }

    /// The place in the source of a place in the text. Between two pieces there can be marks:
    /// `after` wants the place after the letter before them, otherwise it is before the next letter.
    pub fn to_source(&self, offset: usize, after: bool) -> usize {
        let pieces = &self.cell.rich.pieces;
        let len = self.cell.rich.text.len();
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
        let len = self.cell.rich.text.len();
        let end = self.content().end;
        if byte > end {
            return len + byte.min(self.all().end) - end;
        }
        let at = byte.saturating_sub(self.start);
        for piece in &self.cell.rich.pieces {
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
        self.guard(self.put(selection, new))
    }

    /// Replaces a part of the source, such as a link. Does nothing if that is not all in this cell.
    pub fn replace_source(&self, range: Range<usize>, new: &str) -> Change {
        let all = self.all();
        if range.start < all.start || range.end > all.end || range.start > range.end {
            let caret = self.content().end;
            return Change { select: caret..caret, range: caret..caret, text: String::new() };
        }
        let text = clean(new);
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

    /// Completes a change so that the row keeps its cells. Pipes around a row can be left out, but
    /// not where a cell is empty or its text would mean something else at the start of a line. And
    /// a backslash must not touch the next pipe.
    fn guard(&self, change: Change) -> Change {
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
        let text = self.cell.rich.snap(text.start, false)..self.cell.rich.snap(text.end, true);
        let shown = &self.cell.rich.text;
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
        for piece in &self.cell.rich.pieces {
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
        let next = self.cell.rich.pieces.iter().find(|piece| piece.text.end > end);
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
            let block = parse_with(&table_of(&raw), self.syntax).blocks.into_iter().next();
            let table = table_of(&raw);
            if let Some(target) = block.as_ref().and_then(|block| Target::new(&table, block, 0, 0, self.syntax)) {
                let shown = &target.cell.rich.text;
                let offset = target.to_text(at + 1).min(shown.len());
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
                let shown = &self.cell.rich.text;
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
        self.cell.rich.pieces.iter().find(is_around).filter(|_| !selection.is_empty())?;
        let end = selection.start + new.len();
        let change = Change { range: selection.clone(), text: new.into(), select: end..end };
        let shown = &self.cell.rich.text;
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

    /// The text that a cell with this markdown shows.
    fn shown(&self, raw: &str) -> Option<String> {
        let block = parse_with(&table_of(raw), self.syntax).blocks.into_iter().next()?;
        let Kind::Table { mut rows, .. } = block.kind else { return None };
        (rows.first()?.len() == 1).then(|| rows.swap_remove(0).swap_remove(0).rich.text)
    }
}

fn table_of(raw: &str) -> String {
    format!("|{raw}|\n|-|")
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
