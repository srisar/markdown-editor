//! Typing in the text that the preview shows: paragraphs, headings and cells of tables.
//!
//! The preview shows text and the file holds markdown, so a place in one has to be found in the
//! other, and an edit must not leave marks behind that no longer mean anything, or turn text into
//! something else.
use std::ops::Range;

use crate::cells::clean;
use crate::edit::{Change, list_marker, toggle_mark};
use crate::model::{Block, Container, Kind, Rich, Syntax, is_known_tag, open_place, parse_with};

/// A piece of text in the source.
pub struct Target<'a> {
    source: &'a str,
    /// Where its block starts.
    start: usize,
    /// Everything that can be edited.
    all: Range<usize>,
    rich: &'a Rich,
    frame: Frame,
    place: Place,
    syntax: Syntax,
}

/// What decides what a piece of markdown shows when it is looked at by itself.
#[derive(Clone)]
pub(crate) struct Place {
    in_heading: bool,
    /// How many quotes it is in, which is how many `>` its lines can start with.
    quotes: usize,
    /// Without typographic letters: which one a quote becomes depends on what is around it.
    syntax: Syntax,
    /// What the links and footnotes in the text refer to, which is elsewhere in the document.
    definitions: String,
}

impl Place {
    /// The same place, but for a paragraph.
    pub(crate) fn paragraph(&self, quotes: usize) -> Place {
        Place { in_heading: false, quotes, ..self.clone() }
    }
}

/// Definitions for the references in some text: those brackets are marks, and not shown.
fn definitions(raw: &str, start: usize, rich: &Rich) -> String {
    let mut out = String::new();
    for (at, _) in raw.match_indices('[') {
        let inside = |piece: &crate::model::Piece| piece.src.start <= start + at && start + at < piece.src.end;
        if rich.pieces.iter().any(|piece| piece.exact && inside(piece)) {
            continue;
        }
        let Some(end) = raw[at..].find(']').map(|end| at + end + 1) else { break };
        let is_other = raw[end..].starts_with('(') || (raw[end..].starts_with('[') && !raw[end..].starts_with("[]"));
        let label = raw[at..end].replace(['\r', '\n', '>'], " ");
        if !is_other && label.len() > 2 && !label[1..].contains('[') {
            out += &format!("\n\n{label}: x");
        }
    }
    out
}

/// Whether two texts are the same, apart from spaces around them and typographic letters.
fn same(one: &str, other: &str) -> bool {
    let (one, other) = (one.trim(), other.trim());
    one == other || straight(one) == straight(other)
}

/// Text as it is typed, without typographic letters.
pub(crate) fn straight(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '‘' | '’' => out.push('\''),
            '“' | '”' => out.push('"'),
            '–' => out += "--",
            '—' => out += "---",
            '…' => out += "...",
            _ => out.push(c),
        }
    }
    out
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
        let place = Place {
            in_heading: frame == Frame::Heading,
            quotes: quotes(block),
            syntax: Syntax { smart: false, ..syntax },
            definitions: definitions(&source[all.clone()], all.start - start, rich),
        };
        Some(Target { source, start, all, rich, frame, place, syntax })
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
        // A tab at the end of a heading, for one, is part of what is shown.
        let shown = self.rich.pieces.last().map_or(0, |piece| self.start + piece.src.end);
        start..(start + trimmed.len()).max(shown.min(all.end))
    }

    pub(crate) fn place(&self) -> &Place {
        &self.place
    }

    /// Takes in what another text refers to, as they are about to be one.
    pub(crate) fn refer_to(&mut self, other: &Target) {
        self.place.definitions += &other.place.definitions;
    }

    /// Whether it is a heading with a line below it.
    pub(crate) fn is_underlined(&self) -> bool {
        self.frame == Frame::Underlined
    }

    /// Where the line below a heading ends.
    fn underline_end(&self) -> Option<usize> {
        let below = self.source[self.all.end..].trim_start_matches([' ', '\t']);
        let below = below.strip_prefix('\r').unwrap_or(below);
        let below = below.strip_prefix('\n').unwrap_or(below);
        let line = &below[..below.find(['\r', '\n']).unwrap_or(below.len())];
        let is_line = line.contains(['=', '-']) && line.trim_matches([' ', '\t', '>', '=', '-']).is_empty();
        (self.is_underlined() && is_line).then(|| self.source.len() - below.len() + line.len())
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
        let Some(piece) = piece else {
            return self.content().start;
        };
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
        let change = self.remove(text);
        let raw = self.after(&change);
        let breaks = if self.frame == Frame::Cell { 0 } else { leading_breaks(&raw, self.place.quotes) };
        if breaks == 0 {
            return self.guard(change);
        }
        let caret = self.all.start + (change.select.start - self.all.start).saturating_sub(breaks);
        self.guard(Change { range: self.all(), text: raw[breaks..].to_string(), select: caret..caret })
    }

    /// Puts `new`, which is markdown, in place of a part of the source. It goes next to marks
    /// rather than inside them where they would stop working, as with a space after bold text.
    pub fn insert(&self, selection: Range<usize>, new: &str) -> Change {
        let (all, content) = (self.all(), self.content());
        let selection = selection.start.clamp(all.start, all.end)..selection.end.clamp(all.start, all.end);
        let shown = &self.rich.text;
        let (from, to) = (self.to_text(selection.start).min(shown.len()), self.to_text(selection.end).min(shown.len()));
        let to = to.max(from);
        let before = &self.source[all.start..selection.start];
        // Letters that are marks already, as before italic text, can't start anything.
        let is_text = shown.get(..before.len()) == Some(before);
        if new == " " && selection.is_empty() && self.frame == Frame::Paragraph && is_mark(before) && is_text {
            // This is how a heading, a list or a quote is typed.
            let end = selection.end + 1;
            return Change { range: selection, text: new.into(), select: end..end };
        }
        if selection.is_empty() && !content.is_empty() && from == 0 && new.trim().is_empty() {
            // Spaces before the text would do nothing.
            return Change { range: selection.clone(), text: String::new(), select: selection };
        }
        let wanted = format!("{}{new}{}", &shown[..from], &shown[to..]);
        // Spaces at the end are not shown yet, so they don't count.
        let is_right = |change: &Change| {
            if change.range.start < all.start || change.range.end > all.end {
                // More than the text had to change, which was looked at already.
                return true;
            }
            let letters = |text: &str| straight(text).split_whitespace().collect::<String>();
            self.shown(&self.after(change)).is_some_and(|now| letters(&now) == letters(&wanted))
        };
        let change = self.guard(self.put(selection.clone(), new));
        if new == ">"
            && let Some(change) = self.without_tag(selection.clone(), &change)
        {
            return change;
        }
        let is_hidden =
            |at: usize| !self.rich.pieces.iter().any(|piece| (piece.src.start..piece.src.end).contains(&at));
        if new.starts_with(|c: char| c.is_ascii_punctuation())
            && before.rfind('<').is_some_and(|at| is_hidden(all.start - self.start + at) && !before[at..].contains('>'))
            && !is_right(&change)
            && let Some(change) = self.without_brackets(&self.put(selection.clone(), new), &wanted, new.len())
        {
            return tighten(self.source, change);
        }
        if !is_right(&change) {
            let plain = self.put(selection.clone(), new);
            let (raw, at) = (self.after(&plain), plain.select.end - all.start);
            let around = raw.get(..at - new.len()).zip(raw.get(at..));
            if let Some(text) = around.and_then(|(before, after)| as_letter(before, new, after)) {
                let safe = self.guard(self.put(selection.clone(), &text));
                return if is_right(&safe) { safe } else { change };
            }
        }
        if new.contains(|c: char| c.is_whitespace() || (c.is_ascii_punctuation() && !"!#%+,-./:;?@{|}\"'".contains(c))) {
            // These can complete a mark.
            return change;
        }
        // Letters next to marks that are text can make those do something.
        if is_right(&change) {
            return change;
        }
        let (left, right) = self.halves(from, to);
        let left = self.without_loose_marks(&left);
        let end = all.start + left.len() + new.len();
        let safe = Change {
            range: self.all(),
            text: format!("{left}{new}{}", self.without_loose_marks(&right)),
            select: end..end,
        };
        if is_right(&safe) { tighten(self.source, safe) } else { change }
    }

    /// A `>` can complete a tag, as in `List<String>`. If that shows nothing, it stays text.
    fn without_tag(&self, selection: Range<usize>, change: &Change) -> Option<Change> {
        let all = self.all();
        let before = &self.source[all.start..selection.start];
        let start = before.rfind('<')?;
        if is_known_tag(&before[start..]) {
            return None;
        }
        let (from, to) = (self.to_text(selection.start), self.to_text(selection.end));
        let shown = &self.rich.text;
        let wanted = format!("{}>{}", shown.get(..from)?, shown.get(to..)?);
        let now = self.shown(&self.after(change));
        // An address in `<` and `>` is shown without those.
        if now.is_some_and(|now| same(&now, &wanted) || now.contains(&before[start + 1..])) {
            return None;
        }
        let start = all.start + start;
        let text = format!("\\{}>", &self.source[start..selection.start]);
        let end = start + text.len();
        let safe = self.guard(Change { range: start..selection.end, text, select: end..end });
        self.shows(&self.after(&safe), &wanted).then_some(safe)
    }

    /// The markdown of the text before `from` and of the text after `to`, each with its own marks.
    pub fn halves(&self, from: usize, to: usize) -> (String, String) {
        let halves = self.cut(from, to);
        let text = &self.rich.text;
        let (left, right) = (&text[..from.min(text.len())], &text[to.min(text.len())..]);
        // What a line starts with can still get a backslash.
        let is = |raw: &str, wanted: &str| {
            let raw = settle_closed(raw.trim_matches([' ', '\t']), &self.place);
            self.shown(&raw).map_or(raw.is_empty(), |now| same(&now, wanted))
        };
        if self.frame == Frame::Cell || (is(&halves.0, left) && is(&halves.1, right)) {
            return halves;
        }
        // Marks that are just letters can mean something once they are apart from the others.
        let (whole, _) = self.whole(&self.without_loose_marks(self.raw()));
        let blocks = parse_with(&whole, self.syntax).blocks;
        let safe = self.own(&whole, &blocks);
        let halves = safe.filter(|safe| same(&safe.rich.text, text)).map_or(halves, |safe| safe.cut(from, to));
        // The letters matter more than their look.
        let fix = |raw: String, wanted: &str| {
            if is(&raw, wanted) || wanted.contains('\n') || !is(&self.plain(wanted), wanted) {
                raw
            } else {
                self.plain(wanted)
            }
        };
        (fix(halves.0, left), fix(halves.1, right))
    }

    /// The markdown of a part of the text, with its own marks.
    pub fn part(&self, text: Range<usize>) -> String {
        let shown = &self.rich.text;
        let text = text.start.min(shown.len())..text.end.min(shown.len());
        let (whole, _) = self.whole(&self.halves(text.end, text.end).0);
        let blocks = parse_with(&whole, self.syntax).blocks;
        let left = self.own(&whole, &blocks);
        let left = left.filter(|left| left.rich.text.get(..text.start) == shown.get(..text.start));
        let part = left
            .map(|left| left.halves(text.start, text.start).1)
            .filter(|part| self.shows(part, &shown[text.clone()]));
        part.unwrap_or_else(|| self.plain(&shown[text]))
    }

    fn cut(&self, from: usize, to: usize) -> (String, String) {
        let len = self.to_text(self.all.end).max(self.rich.text.len());
        let without = |text: Range<usize>| {
            if text.is_empty() { self.raw().to_string() } else { self.after(&self.remove(text)) }
        };
        let left = without(from.min(len)..len);
        let mut left = left.as_str();
        // Not with a line break at its end.
        while let Some((_, last)) = lines(left, self.place.quotes).split_last().map(|(last, rest)| (rest, *last))
            && !last.0.is_empty()
            && last.1.trim().is_empty()
        {
            left = left[..left.len() - last.0.len() - last.1.len()].trim_end_matches([' ', '\t']);
            left = left.strip_suffix('\\').unwrap_or(left);
        }
        let right = without(0..to.min(len));
        let right =
            if self.frame == Frame::Cell { &right } else { &right[leading_breaks(&right, self.place.quotes)..] };
        let right = lines(right, self.place.quotes).into_iter().skip_while(|(_, body)| body.trim().is_empty());
        let right: String =
            right.enumerate().flat_map(|(index, (mark, body))| [if index == 0 { "" } else { mark }, body]).collect();
        (left.into(), right)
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
        if let Some(change) = self.mark_whole(&selection, mark) {
            return change;
        }
        if mark == "`"
            && let Some(change) = self.as_code(&selection)
        {
            return change;
        }
        let change = toggle_mark(self.raw(), place(selection.start)..place(selection.end), mark);
        let shift = |range: Range<usize>| range.start + all.start..range.end + all.start;
        self.guard(Change { range: shift(change.range), text: change.text, select: shift(change.select) })
    }

    /// Marks inside code are letters, so only the text of the selection goes there. Not needed if it
    /// has no marks.
    fn as_code(&self, selection: &Range<usize>) -> Option<Change> {
        let shown = &self.rich.text;
        let (from, to) = (self.to_text(selection.start), self.to_text(selection.end).min(shown.len()));
        let text = shown.get(from..to).filter(|text| !text.trim().is_empty())?;
        if self.source.get(selection.clone())? == text {
            return None;
        }
        let text = straight(text).replace('\n', " ");
        let text = if self.frame == Frame::Cell { clean(&text) } else { text };
        let (open, close) = if text.contains('`') { ("`` ", " ``") } else { ("`", "`") };
        let new = format!("{open}{text}{close}");
        let change = self.guard(self.put(selection.clone(), &new));
        let words = |text: &str| straight(text).split_whitespace().collect::<String>();
        let is_right = self.shown(&self.after(&change)).is_some_and(|now| words(&now) == words(shown));
        let end = change.select.end.checked_sub(close.len())?;
        is_right.then(|| Change { select: end - text.len()..end, ..change })
    }

    /// The same text, with a backslash before letters that could be marks next to other text.
    pub(crate) fn without_loose_marks(&self, raw: &str) -> String {
        let (whole, before) = self.whole(raw);
        let blocks = parse_with(&whole, self.syntax).blocks;
        let Some(target) = self.own(&whole, &blocks) else {
            return raw.to_string();
        };
        let is_code = |piece: &crate::model::Piece| {
            let is_around =
                |span: &&crate::model::Span| span.range.start <= piece.text.start && piece.text.end <= span.range.end;
            target.rich.spans.iter().any(|span| is_around(&span) && span.style.has(crate::model::Style::CODE))
        };
        let mut out = String::with_capacity(raw.len() + 8);
        let mut at = 0;
        for piece in target.rich.pieces.iter().filter(|piece| piece.exact && !is_code(piece)) {
            let (from, to) = (target.start + piece.src.start - before, target.start + piece.src.end - before);
            for (index, _) in raw[from..to].match_indices(['*', '_', '~', '`', '[', ']', '=', '^', '$', '<']) {
                out += &raw[at..from + index];
                out.push('\\');
                at = from + index;
            }
        }
        out + &raw[at..]
    }

    /// Marks a selection of which some parts have these marks already: those go, or they would end
    /// the new ones.
    fn mark_whole(&self, selection: &Range<usize>, mark: &str) -> Option<Change> {
        let (from, to) = (self.to_text(selection.start), self.to_text(selection.end).min(self.rich.text.len()));
        let inside = |piece: &&crate::model::Piece| piece.text.start < to && piece.text.end > from;
        let pieces: Vec<_> = self.rich.pieces.iter().filter(inside).collect();
        let (first, last) = (pieces.first()?, pieces.last()?);
        let at = |piece: &crate::model::Piece, offset: usize| {
            self.start
                + if piece.exact {
                    piece.src.start + offset - piece.text.start
                } else if offset > piece.text.start {
                    piece.src.end
                } else {
                    piece.src.start
                }
        };
        let (mut start, mut end) = (at(first, from.max(first.text.start)), at(last, to.min(last.text.end)));
        let is_one = |marks: &str, end: bool| {
            let rest = if end { marks.strip_suffix(mark) } else { marks.strip_prefix(mark) };
            rest.is_some_and(|rest| if end { !rest.ends_with(&mark[..1]) } else { !rest.starts_with(&mark[..1]) })
        };
        let mut kept = String::new();
        let mut found = 0;
        let mut previous = start;
        for piece in &pieces {
            let (low, high) = (at(piece, from.max(piece.text.start)), at(piece, to.min(piece.text.end)));
            let gap = &self.source[previous..low];
            if gap.contains(mark) && !gap.contains(&mark.repeat(2)) {
                found += 1;
                kept += &gap.replacen(mark, "", 1);
            } else {
                kept += gap;
            }
            kept += &self.source[low..high];
            previous = high;
        }
        // All of the outermost marks go when only one of a pair is in the selection.
        if found % 2 == 1 {
            if is_one(&self.source[end..self.all.end], false) {
                end += mark.len();
            } else if is_one(&self.source[self.all.start..start], true) {
                start -= mark.len();
            }
        }
        if found == 0 {
            return None;
        }
        let text = format!("{mark}{kept}{mark}");
        let select = start + mark.len()..start + text.len() - mark.len();
        let change = Change { range: start..end, text, select };
        self.shows(&self.after(&change), &self.rich.text).then_some(change)
    }

    fn guard(&self, change: Change) -> Change {
        if self.frame == Frame::Cell { self.guard_cell(change) } else { self.guard_text(change) }
    }

    /// Completes a change so that the text stays one paragraph or heading.
    fn guard_text(&self, change: Change) -> Change {
        let raw = self.after(&change);
        let shift = |at: usize| at.saturating_sub(self.all.start);
        let (mut text, mut select) = self.settle(&raw, shift(change.select.start)..shift(change.select.end));
        let before = &self.source[..self.all.start];
        let (indent, blank) =
            (before.len() - before.trim_end_matches(' ').len(), text.len() - text.trim_start_matches(' ').len());
        if indent > 0 && blank > 0 && indent + blank > 3 && blank < text.len() {
            // Together, these would make it code.
            text.replace_range(..blank, "");
            select = select.start.saturating_sub(blank)..select.end.saturating_sub(blank);
        }
        if text.is_empty() {
            // The line below a heading would be a line across the page without it.
            let end = self.underline_end().unwrap_or(self.all.end);
            if let Some((line, above)) = item_below_text(self.source, self.all.start) {
                let at = line + above.len();
                return tighten(self.source, Change { range: line..end, text: above, select: at..at });
            }
            if end > self.all.end {
                return Change { range: self.all.start..end, text, select: self.all.start..self.all.start };
            }
        }
        if text == raw {
            return change;
        }
        let select = select.start + self.all.start..select.end + self.all.start;
        tighten(self.source, Change { range: self.all(), text, select })
    }

    /// Makes markdown show as text in this place, without starting anything else.
    pub fn settle(&self, raw: &str, select: Range<usize>) -> (String, Range<usize>) {
        let (text, select) = settle(raw, select, &self.place);
        // The line below a heading would not go with the start of a list.
        if self.is_underlined() { close(text, select) } else { (text, select) }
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
            // Marks that end with the text stay: only the spaces after it are deleted.
            let end = content.end;
            let place = |at: usize| {
                if at > shown.len() { self.to_source(at, true) } else { end }
            };
            let range = if text.is_empty() {
                self.to_source(text.start, true)..self.to_source(text.start, true)
            } else {
                place(text.start)..place(text.end)
            };
            return Change { select: range.start..range.start, text: String::new(), range };
        }
        // The spaces after the text, if any of those are deleted too.
        let extra = text.end.saturating_sub(shown.len());
        let end = text.end - extra;
        let absolute = |at: usize| self.start + at;
        let between = |from: usize, to: usize| self.source.get(from..to).unwrap_or("");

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
                gaps.push(between(last, absolute(piece.src.start)));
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
                gaps.push(between(last, range.end));
            }
            Some(_) => {}
            None => {
                gaps.push(between(last, content.end));
                range.end = content.end + extra;
            }
        }
        range.end = range.end.max(range.start);

        // Which marks belong together can't be told from the marks alone, so try, and keep what
        // leaves the right text.
        let is_known = self.shows(self.raw(), shown);
        let wanted = is_known.then(|| format!("{}{}", &shown[..text.start], &shown[end..]));
        let mut first = None;
        for how in [Cancel::Equal, Cancel::Shorter, Cancel::Nothing] {
            let (text, caret) = join(&gaps, left, how);
            let caret = range.start + caret;
            let change = Change { range: range.clone(), text, select: caret..caret };
            // A backslash could now be right before a sign.
            let next = format!("{}{}", change.text, &self.source[range.end..self.all.end]);
            let change = match as_letter(
                &self.source[self.all.start..range.start],
                &next.chars().take(1).collect::<String>(),
                "",
            ) {
                Some(_) if wanted.is_some() && self.shows(&self.after(&change), wanted.as_deref().unwrap_or("")) => {
                    change
                }
                Some(_) => Change { text: format!("\\{}", change.text), select: caret + 1..caret + 1, ..change },
                None => change,
            };
            let is_right = wanted.as_ref().is_none_or(|wanted| self.shows(&self.after(&change), wanted));
            if is_right {
                return change;
            }
            first = first.or(Some(change));
        }
        let first = first.unwrap_or_default();
        if let Some(wanted) = &wanted
            && !self.shows(&self.settle(&self.after(&first), 0..0).0, wanted)
            && let Some(change) = self.remove_from_letters(text, wanted)
        {
            return change;
        }
        wanted.and_then(|wanted| self.without_brackets(&first, &wanted, 0)).unwrap_or(first)
    }

    /// Deletes from the same text, but with a backslash before the marks that are just letters: one
    /// could find another now that there is less between them.
    fn remove_from_letters(&self, text: Range<usize>, wanted: &str) -> Option<Change> {
        let safe = self.without_loose_marks(self.raw());
        if safe == self.raw() {
            return None;
        }
        let (whole, before) = self.whole(&safe);
        let blocks = parse_with(&whole, self.syntax).blocks;
        let target = self.own(&whole, &blocks)?;
        if self.frame == Frame::Cell || target.rich.text != self.rich.text {
            return None;
        }
        let change = target.remove(text);
        let mut out = safe.clone();
        let place = |at: usize| at.checked_sub(before).filter(|at| safe.is_char_boundary(*at));
        out.replace_range(place(change.range.start)?..place(change.range.end)?, &change.text);
        let caret = self.all.start + place(change.range.start)? + (change.select.start - change.range.start);
        self.shows(&out, wanted).then(|| Change { range: self.all(), text: out, select: caret..caret })
    }

    /// An address in `<` and `>` can stop being one when it is changed. What is left would then
    /// show those, or be taken for HTML and vanish. The caret comes after `typed` new bytes.
    fn without_brackets(&self, change: &Change, wanted: &str, typed: usize) -> Option<Change> {
        let raw = self.after(change);
        let caret = change.select.start.checked_sub(self.all.start)?;
        let (before, after) = (raw.get(..caret)?, raw.get(caret..)?);
        // One that was just typed doesn't count.
        let start = before.get(..before.len().checked_sub(typed)?)?.rfind('<').or_else(|| {
            let marks = after.len() - after.trim_start_matches(['*', '_', '~', '=']).len();
            after[marks..].starts_with('<').then_some(caret + marks)
        })?;
        let from = caret.max(start + 1);
        let end = from + raw[from..].find('>')?;
        let text = format!("{}{}{}", &raw[..start], &raw[start + 1..end], &raw[end + 1..]);
        let caret = self.all.start + caret - (caret > start) as usize;
        self.shows(&text, wanted).then(|| Change { range: self.all(), text, select: caret..caret })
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
            let blocks = parse_with(&whole, self.syntax).blocks;
            if let Some(target) = self.own(&whole, &blocks) {
                let shown = &target.rich.text;
                let offset = target.to_text(at + before).min(shown.len());
                let wanted = format!("{}{new}{}", &shown[..offset], &shown[offset..]);
                let is_right = |place: &usize| {
                    let raw = format!("{}{new}{}", &raw[..*place], &raw[*place..]);
                    self.shows(&raw, &wanted)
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
                if !self.shows(&self.after(&change), &wanted)
                    && let Some(change) = self.without_brackets(&change, &wanted, new.len())
                {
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
        self.shows(&self.after(&change), &wanted).then_some(change)
    }

    /// The markdown between the pipes after a change.
    fn after(&self, change: &Change) -> String {
        let all = self.all();
        let (before, after) = (&self.source[all.start..change.range.start], &self.source[change.range.end..all.end]);
        format!("{before}{}{after}", change.text)
    }

    /// A document with this markdown in the same kind of place, and where it is in there.
    fn whole(&self, raw: &str) -> (String, usize) {
        let definitions = &self.place.definitions;
        match self.frame {
            Frame::Cell => (format!("|{raw}|\n|-|{definitions}"), 1),
            Frame::Heading => (format!("# {raw}{definitions}"), 2),
            _ => {
                let parts = lines(raw, self.place.quotes)
                    .into_iter()
                    .flat_map(|(mark, body)| [mark.replace('>', " "), body.to_string()]);
                (parts.chain([definitions.clone()]).collect(), 0)
            }
        }
    }

    /// The text in a document from `whole`, which can also have the text of footnotes.
    fn own<'b>(&self, whole: &'b str, blocks: &'b [Block]) -> Option<Target<'b>> {
        let end = whole.len() - self.place.definitions.len();
        let block = blocks.first().filter(|block| block.src.start < end)?;
        Target::new(whole, block, 0, 0, self.syntax)
    }

    /// Whether this markdown shows this text here.
    fn shows(&self, raw: &str, wanted: &str) -> bool {
        self.shown(raw).is_some_and(|now| same(&now, wanted))
    }

    /// Markdown that shows exactly this text of the document.
    pub(crate) fn plain(&self, text: &str) -> String {
        if self.syntax.smart { plain(&straight(text)) } else { plain(text) }
    }

    /// The text that this markdown shows in this place.
    pub fn shown(&self, raw: &str) -> Option<String> {
        if self.frame != Frame::Cell {
            return text_shown(raw, &self.place);
        }
        let block = parse_with(&self.whole(raw).0, self.place.syntax).blocks.into_iter().next()?;
        let Kind::Table { mut rows, .. } = block.kind else {
            return None;
        };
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
        // While something is typed before the line below a heading, that can be a `#`.
        let is_shown = rich.pieces.first().is_some_and(|piece| block.src.start + piece.src.start < start + hashes);
        if (1..=6).contains(&hashes) && !is_shown && (text > start + hashes || text == line_end(start)) {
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
            None => {
                line.trim_end_matches(blank).len().min(line.trim_end_matches(blank).find(blank).unwrap_or(usize::MAX))
            }
        };
        let mark = if line.starts_with(blank) || line.is_empty() || !is_marker(line) { 0 } else { mark };
        let at = skip(start + mark);
        // It can have line breaks, which are not text either.
        let end = line_end(at);
        let end = if source[at..end].starts_with("<br") { end } else { at };
        return Some((at..end, Frame::Paragraph));
    }
    let end = line_end(last);
    let end = if source[last..end].trim_matches(blank).is_empty() { end } else { last };
    Some((start.min(end)..end.max(pieces_end), Frame::Paragraph))
}

/// The mark of an empty item right below text would make that text a heading. If `at` is after the
/// mark of an item in such a place, returns where its line starts, and what to put there so that
/// there is an empty line between them.
pub(crate) fn item_below_text(source: &str, at: usize) -> Option<(usize, String)> {
    let line = source[..at].rfind('\n')? + 1;
    let above = source[..line].strip_suffix('\n')?;
    let eol = if above.ends_with('\r') { "\r\n" } else { "\n" };
    let above = above.trim_end_matches('\r');
    let above = &above[above.rfind('\n').map_or(0, |start| start + 1)..];
    let start = |line: &str| line.len() - line.trim_start_matches([' ', '\t', '>']).len();
    let (lead, column) = (&source[line..at], start(&source[line..at]));
    let is_text = !above[start(above)..].is_empty() && !is_marker(&above[start(above)..]) && start(above) <= column;
    (is_text && is_marker(&lead[column..])).then(|| (line, format!("{}{eol}{lead}", lead[..column].trim_end())))
}

/// Whether a line starts with the mark of an item or a footnote.
pub(crate) fn is_marker(line: &str) -> bool {
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    line.starts_with(['-', '+', '*'])
        || line.starts_with("[^")
        || (digits > 0 && line[digits..].starts_with(['.', ')']))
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
pub(crate) fn text_shown(raw: &str, place: &Place) -> Option<String> {
    let in_heading = place.in_heading;
    if raw.trim().is_empty() {
        return Some(String::new());
    }
    let mut whole = if in_heading {
        format!("# {raw}")
    } else {
        let parts = lines(raw, place.quotes);
        if parts.iter().any(|(_, body)| body.trim_start_matches([' ', '\t']).starts_with('>')) {
            // An empty quote shows nothing, but is one.
            return None;
        }
        let parts = parts.into_iter().enumerate();
        parts.map(|(index, (_, body))| if index == 0 { body.to_string() } else { format!("\n{body}") }).collect()
    };
    let len = whole.len();
    whole += &place.definitions;
    let mut blocks = parse_with(&whole, place.syntax).blocks;
    // The text of footnotes comes after it.
    blocks.retain(|block| block.src.start < len);
    let block = blocks.pop().filter(|block| blocks.is_empty() && block.containers.is_empty())?;
    match block.kind {
        Kind::Paragraph(rich) if !in_heading && !rich.pieces.is_empty() => Some(rich.text),
        Kind::Heading { text, .. } if in_heading => Some(text.text),
        _ => None,
    }
}

/// See `Target::settle`.
pub(crate) fn settle(raw: &str, select: Range<usize>, place: &Place) -> (String, Range<usize>) {
    let quotes = place.quotes;
    if raw.trim_matches([' ', '\t']).is_empty() {
        return (String::new(), 0..0);
    }
    let (text, select) = join_empty_lines(raw, select, quotes);
    if place.in_heading {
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
    // A mark alone on a line further down is close enough to a list to say that it isn't one.
    let is_loose_mark = |(index, body): (usize, &str)| index > 0 && is_mark(body.trim());
    let has_loose = lines(&text, quotes).into_iter().map(|(_, body)| body).enumerate().any(is_loose_mark);
    if is_half || (!has_loose && text_shown(&text, place).is_some()) {
        return (text, select);
    }
    let (mut text, mut select) = (text, select);
    let by_itself = place.paragraph(0);
    // First the lines that are something else by themselves, then whatever else there is.
    for all in [false, true] {
        if all && text_shown(&text, place).is_some() {
            break;
        }
        let count = lines(&text, quotes).len();
        for index in 0..count {
            let parts = lines(&text, quotes);
            let (_, body) = parts[index];
            let whole = if index == 0 { body.to_string() } else { format!("x\n{body}") };
            if body.trim().is_empty()
                || (!all && !is_loose_mark((index, body)) && text_shown(&whole, &by_itself).is_some())
            {
                continue;
            }
            let start = body.as_ptr() as usize - text.as_ptr() as usize;
            let mark = body.len() - body.trim_start_matches([' ', '\t']).len();
            let digits = body[mark..].len() - body[mark..].trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let mark = mark + digits;
            if body[mark..].starts_with(|c: char| c.is_ascii_punctuation() && c != '\\') {
                (text, select) = escape(&text, start + mark, select);
            }
            if all && text_shown(&text, place).is_some() {
                return (text, select);
            }
        }
    }
    (text, select)
}

/// As `settle`, for text that the caret leaves: a `-` by itself would become a list.
pub(crate) fn settle_closed(raw: &str, place: &Place) -> String {
    let text = settle_start(raw, place);
    if place.in_heading { text } else { close(text, 0..0).0 }
}

/// As `settle`, for text that starts a paragraph: not with a line break.
pub(crate) fn settle_start(raw: &str, place: &Place) -> String {
    let breaks = if place.in_heading { 0 } else { leading_breaks(raw, place.quotes) };
    settle(&raw[breaks..], 0..0, place).0
}

fn close(text: String, select: Range<usize>) -> (String, Range<usize>) {
    if is_mark(&text) || matches!(text.as_str(), "--" | "**") {
        let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        return escape(&text, digits, select);
    }
    (text, select)
}

/// The length of the lines at the start that are only line breaks.
fn leading_breaks(raw: &str, quotes: usize) -> usize {
    let parts = lines(raw, quotes);
    let is_break = |(index, (_, body)): (usize, &(&str, &str))| {
        let rest = ["<br>", "<br/>", "<br />"].iter().fold(body.to_string(), |rest, tag| rest.replace(tag, ""));
        let rest = rest.trim();
        (rest.is_empty() && body.contains('<')) || (index + 1 < parts.len() && matches!(rest, "" | "\\"))
    };
    let count = parts.iter().enumerate().take_while(|(index, part)| is_break((*index, *part))).count();
    if parts[..count].iter().all(|(_, body)| body.trim().is_empty()) {
        return 0;
    }
    parts.get(count).map_or(raw.len(), |(_, body)| body.as_ptr() as usize - raw.as_ptr() as usize)
}

/// What to write for a sign that would do something together with the one next to it: a backslash
/// and a sign, or a `!` and a link.
pub(crate) fn as_letter(before: &str, new: &str, after: &str) -> Option<String> {
    let mut letters = new.chars();
    let letter = letters.next().filter(|c| c.is_ascii_punctuation() && letters.next().is_none())?;
    let after = after.chars().next();
    let is_odd = (before.len() - before.trim_end_matches('\\').len()) % 2 == 1;
    let escaped = match letter {
        '\\' => after.is_some_and(|c| c.is_ascii_punctuation() || matches!(c, '\r' | '\n')),
        '!' => after == Some('['),
        _ => false,
    };
    let mark = |is: bool| if is { "\\" } else { "" };
    (is_odd || escaped).then(|| format!("{}{}{letter}", mark(is_odd), mark(escaped)))
}

/// Whether this is a line across the page.
pub(crate) fn is_rule(text: &str) -> bool {
    text.len() >= 3 && ['-', '*', '_'].iter().any(|mark| text.trim_start_matches(*mark).is_empty())
}

/// Markdown that shows exactly this text.
pub(crate) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out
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
                out.push_str(if out.is_empty() {
                    " "
                } else if before.is_empty() {
                    ""
                } else {
                    "<br>"
                });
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
