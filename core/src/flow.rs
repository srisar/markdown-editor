//! Typing between the blocks of the preview: what Enter, Backspace, Delete and Tab do, and what
//! happens to a selection over several paragraphs.
//!
//! Each block has lines in the source that start with the marks of the lists and quotes that it is
//! in. Moving text from one block to another gives it the marks of its new place.
use std::ops::Range;

use crate::edit::{Change, list_marker};
use crate::model::{
    Block, Container, Kind, Marker, Rich, Style, Syntax, alert_title, has_address_below, is_empty_alert, parse_with,
};
use crate::typing::{
    Target, as_letter, is_marker, is_rule, lines, quotes, settle, settle_closed, settle_start, straight, tighten,
};

/// A place in the text of a paragraph or heading, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Point {
    pub block: usize,
    pub offset: usize,
}

pub struct Page<'a> {
    pub source: &'a str,
    pub blocks: &'a [Block],
    pub syntax: Syntax,
    /// The line ending of the document.
    pub eol: &'a str,
}

const BLANK: [char; 2] = [' ', '\t'];

/// The same width, but only with the marks that each line needs.
pub(crate) fn blank_out(lead: &str) -> String {
    let mut out = String::new();
    for c in lead.chars() {
        if out.ends_with('>') && !matches!(c, '>' | ' ' | '\t') {
            // The space after the mark of a quote is a part of it. For `>-` there has to be one more.
            out.push(' ');
        }
        out.push(if matches!(c, '>' | '\t') { c } else { ' ' });
    }
    out
}

/// How long the marks of quotes are at the start of a line.
pub(crate) fn quote_len(lead: &str) -> usize {
    lead.rfind('>').map_or(0, |at| at + 1 + lead[at + 1..].starts_with(' ') as usize)
}

fn is_task(text: &str) -> bool {
    ["[ ] ", "[x] ", "[X] "].iter().any(|task| text.starts_with(task))
}

/// Whether a line has nothing but the marks of quotes.
fn is_empty_line(line: &str) -> bool {
    line.trim_matches([' ', '\t', '>', '\r', '\n']).is_empty()
}

/// Makes a line to type in for an alert without text, or finds the empty one that is there. The title of
/// the alert, such as `> [!TIP]`, is on the line with the byte `at`.
pub fn fill_alert(source: &str, at: usize, eol: &str) -> Option<Change> {
    let (end, lead) = alert_title(source, at)?;
    let gap = |end| if has_address_below(source, end) { format!("{eol}{}", lead.trim_end()) } else { String::new() };
    let start = end + if source[end..].starts_with("\r\n") { 2 } else { 1 };
    let below = source.get(start..).unwrap_or("");
    let line = &below[..below.find(['\n', '\r']).unwrap_or(below.len())];
    if is_empty_line(line) && line.trim_end() == lead.trim_end() {
        let end = start + line.len();
        let space = if line.ends_with('>') { " " } else { "" };
        let at = end + space.len();
        return Some(Change { range: end..end, text: format!("{space}{}", gap(end)), select: at..at });
    }
    let text = format!("{eol}{lead}");
    let at = end + text.len();
    Some(Change { range: end..end, text: format!("{text}{}", gap(end)), select: at..at })
}

/// Whether markdown shows two pieces of text next to each other.
fn shows(target: &Target, raw: &str, before: &str, after: &str) -> bool {
    let words = |text: &str| straight(text).split_whitespace().map(str::to_string).collect::<Vec<_>>();
    // What it starts with can still get a backslash.
    let raw = settle(raw, 0..0, target.place()).0;
    target.shown(&raw).is_some_and(|now| words(&now) == words(&format!("{before}{after}")))
}

/// Loose marks in one piece of text can find some in the other one, and some marks can't be next to
/// each other. The letters matter more than their look.
fn meet(target: &Target, left: (&str, &str), right: (&str, &str)) -> (String, String) {
    let versions = |(raw, text): (&str, &str)| {
        let mut all = vec![raw.to_string(), target.without_loose_marks(raw)];
        if !text.contains('\n') {
            all.push(target.plain(text));
        }
        all
    };
    let (lefts, rights) = (versions(left), versions(right));
    for step in 0..lefts.len() + rights.len() - 1 {
        for one in 0..=step {
            let (Some(first), Some(last)) = (lefts.get(one), rights.get(step - one)) else {
                continue;
            };
            if shows(target, &format!("{first}{last}"), left.1, right.1) {
                return (first.clone(), last.clone());
            }
        }
    }
    (left.0.to_string(), right.0.to_string())
}

impl<'a> Page<'a> {
    pub(crate) fn target(&self, block: usize) -> Option<Target<'a>> {
        let block = self.blocks.get(block)?;
        if matches!(block.kind, Kind::Table { .. }) {
            return None;
        }
        Target::new(self.source, block, 0, 0, self.syntax)
    }

    fn rich(&self, block: usize) -> &'a Rich {
        match &self.blocks[block].kind {
            Kind::Paragraph(rich) | Kind::Heading { text: rich, .. } => rich,
            _ => unreachable!("only for blocks with a target"),
        }
    }

    fn is_heading(&self, block: usize) -> bool {
        matches!(self.blocks[block].kind, Kind::Heading { .. })
    }

    /// Whether it is a heading with `#`, which has only one line.
    fn is_one_line(&self, block: usize) -> bool {
        self.is_heading(block) && self.source[self.mark_start(block)..].starts_with('#') && {
            let mark = self.mark_start(block);
            self.target(block).is_some_and(|target| target.all().start > mark)
        }
    }

    fn line_start(&self, at: usize) -> usize {
        self.source[..at].rfind(['\n', '\r']).map_or(0, |found| found + 1)
    }

    fn line_end(&self, at: usize) -> usize {
        self.source[at..].find(['\n', '\r']).map_or(self.source.len(), |found| found + at)
    }

    /// Where the line above the one at `at` is, without its line break.
    fn line_above(&self, at: usize) -> Option<Range<usize>> {
        let above = &self.source[..self.line_start(at)];
        let end = above.strip_suffix("\r\n").or_else(|| above.strip_suffix(['\n', '\r']))?.len();
        Some(self.line_start(end)..end)
    }

    /// The start of the line after the one that ends at `end`.
    fn next_line(&self, end: usize) -> Option<usize> {
        let rest = &self.source[end..];
        let len = if rest.starts_with("\r\n") { 2 } else { 1 };
        (rest.len() >= len).then_some(end + len)
    }

    /// Where a block starts, after the marks of what it is in.
    fn mark_start(&self, block: usize) -> usize {
        let src = &self.blocks[block].src;
        if self.is_heading(block) {
            return src.start + self.source[src.start..].len()
                - self.source[src.start..].trim_start_matches(BLANK).len();
        }
        self.target(block).map_or(src.start, |target| target.all().start)
    }

    /// Where the last line of a block ends.
    pub(crate) fn end(&self, block: usize) -> usize {
        let src = &self.blocks[block].src;
        let mut end = src.start + self.source[src.clone()].trim_end_matches(['\n', '\r']).len();
        if let Some(target) = self.target(block) {
            end = end.max(target.all().end);
        }
        self.line_end(end)
    }

    /// The marks of an item or quote at each level, on the first line of the block. The mark of a
    /// task is not part of it. A level whose mark is on a line above has none.
    fn levels(&self, block: usize) -> Option<Vec<Range<usize>>> {
        let marks = self.blocks[block].containers.iter();
        let count = marks.filter(|container| matches!(container, Container::Item { marker: Some(_) })).count();
        (0..=count).find_map(|above| self.levels_after(block, above))
    }

    /// The same, when the marks of the first items are on lines above.
    fn levels_after(&self, block: usize, mut above: usize) -> Option<Vec<Range<usize>>> {
        let end = self.mark_start(block);
        let mut at = self.line_start(end);
        let skip = |at: usize| at + self.source[at..end].len() - self.source[at..end].trim_start_matches(BLANK).len();
        let mut out = Vec::new();
        for container in &self.blocks[block].containers {
            let len = match container {
                Container::Item { marker: None } => 0,
                Container::Item { .. } if above > 0 => {
                    above -= 1;
                    0
                }
                Container::Quote(_) => {
                    at = skip(at);
                    let rest = &self.source[at..end];
                    if !rest.starts_with('>') {
                        return None;
                    }
                    1 + rest[1..].starts_with(' ') as usize
                }
                Container::Item { marker: Some(marker) } => {
                    at = skip(at);
                    let rest = &self.source[at..end];
                    match marker {
                        Marker::Footnote(_) => {
                            let len = rest.find("]:")? + 2;
                            len + rest[len..].len() - rest[len..].trim_start_matches(BLANK).len()
                        }
                        _ => match list_marker(rest) {
                            Some((_, len)) => len - if is_task(&rest[len.saturating_sub(4)..]) { 4 } else { 0 },
                            None if is_marker(rest.trim_end()) => rest.trim_end().len(),
                            None => return None,
                        },
                    }
                }
            };
            out.push(at..at + len);
            at += len;
        }
        Some(out)
    }

    /// What a line of text starts with inside the first `depth` things that a block is in.
    fn lead(&self, block: usize, depth: usize) -> String {
        let end = self.mark_start(block);
        let start = self.line_start(end);
        let levels = self.levels(block);
        let end = match &levels {
            Some(levels) if depth < levels.len() => levels[depth].start,
            // Without the mark of a task.
            Some(levels) => levels.last().filter(|level| !level.is_empty()).map_or(end, |level| level.end),
            None => end,
        };
        let mut out = String::new();
        let mut at = start;
        // However long the mark of a footnote is, its other lines start with four spaces.
        for (level, container) in levels.iter().flatten().zip(&self.blocks[block].containers) {
            let is_note = matches!(container, Container::Item { marker: Some(Marker::Footnote(_)) });
            if is_note && !level.is_empty() && level.end <= end {
                out += &blank_out(&self.source[at..level.start]);
                out += if out.ends_with('>') { "     " } else { "    " };
                at = level.end;
            }
        }
        out + &blank_out(&self.source[at..end.max(at)])
    }

    pub(crate) fn lead_of(&self, block: usize) -> String {
        let mut lead = self.lead(block, self.blocks[block].containers.len());
        if !matches!(self.blocks[block].containers.last(), Some(Container::Item { .. })) {
            // Text can start with a few spaces that mean nothing.
            lead.truncate(quote_len(&lead));
        }
        lead
    }

    /// Whether the marks before a place are only those that every line has.
    fn starts_line(&self, at: usize) -> bool {
        is_empty_line(&self.source[self.line_start(at)..at])
    }

    /// Whether there is text on the line above, which would go on with what comes below it.
    fn touches_above(&self, at: usize) -> bool {
        self.starts_line(at) && self.line_above(at).is_some_and(|line| !is_empty_line(&self.source[line]))
    }

    /// Where to start and what to put there so that a block is apart from the line above.
    pub(crate) fn apart(&self, at: usize, lead: &str) -> (usize, String) {
        if !self.touches_above(at) {
            return (at, String::new());
        }
        (self.line_start(at), format!("{}{}{lead}", lead.trim_end(), self.eol))
    }

    /// Whether there is text on the line after the one that ends at `end`.
    pub(crate) fn touches_below(&self, end: usize) -> bool {
        self.next_line(end).is_some_and(|start| {
            let line = &self.source[start..self.line_end(start)];
            // Far to the right, the mark of a quote is just a letter.
            let is_far = line.starts_with('\t') || line.starts_with("    ");
            !is_empty_line(line) || (is_far && !line.trim_matches(BLANK).is_empty())
        })
    }

    /// The level of the list that a block is in, if that is the innermost thing.
    fn item(&self, block: usize) -> Option<usize> {
        let depth = self.blocks[block].containers.len().checked_sub(1)?;
        if !matches!(self.blocks[block].containers[depth], Container::Item { .. }) {
            return None;
        }
        let first = self.first_of(block, depth);
        let is_note =
            matches!(self.blocks[first].containers[depth], Container::Item { marker: Some(Marker::Footnote(_)) });
        (!is_note).then_some(depth)
    }

    fn are_in_the_same(&self, one: usize, other: usize) -> bool {
        let kinds = |block: usize| {
            self.blocks[block].containers.iter().map(|container| matches!(container, Container::Quote(_)))
        };
        kinds(one).eq(kinds(other))
    }

    /// The first block of the item at a level.
    fn first_of(&self, block: usize, depth: usize) -> usize {
        let is_first = |index: &usize| {
            matches!(self.blocks[*index].containers.get(depth), Some(Container::Item { marker: Some(_) }) | None)
        };
        (0..=block).rev().find(is_first).unwrap_or(block)
    }

    /// The last block of the item at a level.
    fn last_of(&self, block: usize, depth: usize) -> usize {
        let goes_on =
            |index: &usize| matches!(self.blocks[*index].containers.get(depth), Some(Container::Item { marker: None }));
        (block + 1..self.blocks.len()).take_while(goes_on).last().unwrap_or(block)
    }

    /// Text with the start of its lines right for another place.
    fn relead(&self, raw: &str, from: usize, lead: &str) -> String {
        let parts = lines(raw, quotes(&self.blocks[from]));
        let mut out = String::with_capacity(raw.len());
        for (index, (_, body)) in parts.into_iter().enumerate() {
            if index > 0 {
                out += self.eol;
                out += lead;
            }
            out += body;
        }
        out
    }

    /// Text on one line, for a heading.
    fn one_line(&self, raw: &str, from: usize) -> String {
        let parts = lines(raw, quotes(&self.blocks[from]));
        let last = parts.len() - 1;
        let ends = |(index, (_, body)): (usize, (&str, &str))| {
            let body = if index == last { body } else { body.trim_end_matches(BLANK) };
            body.strip_suffix('\\').filter(|_| index < last).unwrap_or(body).to_string()
        };
        parts.into_iter().enumerate().map(ends).collect::<Vec<_>>().join(" ")
    }

    /// Moves lines to the left or right, those that have something there. `column` is where their
    /// text starts now.
    fn shift(&self, lines: Range<usize>, column: usize, by: isize) -> String {
        let mut out = String::new();
        for line in self.source[lines].split_inclusive('\n') {
            let text = line.trim_end_matches(['\r', '\n']);
            // Lines can start further to the left than they should.
            let lead = text.len() - text.trim_start_matches([' ', '\t', '>']).len();
            if text.trim_matches(BLANK).is_empty() || by == 0 {
                out += line;
            } else if by > 0 {
                let at = column.min(lead);
                out += &text[..at];
                out.extend(std::iter::repeat_n(' ', by as usize));
                out += &line[at..];
            } else {
                let start = column.saturating_sub(by.unsigned_abs()).min(lead);
                let spaces = text[start..lead].len() - text[start..lead].trim_start_matches(' ').len();
                out += &line[..start];
                out += &line[start + spaces.min(by.unsigned_abs())..];
            }
        }
        out
    }

    /// The change that puts `text` in place of a part of the source, with the caret in it.
    fn change(&self, range: Range<usize>, text: String, caret: usize) -> Option<Change> {
        let caret = range.start + caret;
        Some(tighten(self.source, Change { range, text, select: caret..caret }))
    }

    /// What Enter does. A selection is in one block.
    pub fn enter(&self, from: Point, to: Point) -> Option<Change> {
        let block = from.block;
        let target = self.target(block)?;
        let containers = &self.blocks[block].containers;
        let lead = self.lead_of(block);
        let all = target.all();
        if self.rich(block).text.is_empty() {
            return match containers.last() {
                _ if self.is_heading(block) => self.backspace(block),
                Some(Container::Quote(_)) => self.leave_quote(block),
                Some(Container::Item { .. }) if self.item(block).is_some() => self.leave_item(block),
                _ => None,
            };
        }
        let (left, right) = target.halves(from.offset, to.offset);
        let (left, right) = (left.trim_matches(BLANK), right.trim_matches(BLANK));
        if target.is_underlined() && left.is_empty() && from != to {
            // The line below it would be left without text.
            return Some(target.delete(from.offset..to.offset));
        }
        let place = target.place().paragraph(quotes(&self.blocks[block]));
        let end = self.end(block);
        let tail = &self.source[all.end..end];
        let at_start = left.is_empty();
        let right = self.relead(right, block, &lead);
        let right = settle_start(&right, &place);
        let written = self.source[all.start..target.to_source(from.offset, true).max(all.start)].trim();
        let typed = self.rich(block).text[..from.offset.min(self.rich(block).text.len())].trim();
        let left = if is_rule(typed) || is_rule(written) {
            // Three of these are a line across the page. As text, they can look like one dash.
            (if is_rule(typed) { typed } else { written }).to_string()
        } else if self.is_heading(block) {
            left.to_string()
        } else {
            settle_closed(left, &place)
        };

        if let Some(depth) = self.item(block) {
            let first = self.first_of(block, depth);
            let mark = self.levels(first)?[depth].clone();
            if mark.is_empty() {
                return None;
            }
            let next = self.next_mark(first, &mark);
            let loose = !self.blocks[first].tight && matches!(self.blocks[first].kind, Kind::Paragraph(_));
            let outer = self.lead(first, depth);
            let gap = if loose { format!("{}{}", outer.trim_end(), self.eol) } else { String::new() };
            let right = if is_task(&format!("{right} ")) && !is_task(&next[next.len().saturating_sub(4)..]) {
                format!("\\{right}")
            } else {
                right
            };
            let (from, left) = if at_start && first == block && self.is_below_text(block, depth) {
                let line = self.line_start(all.start);
                (line, format!("{}{}{}", outer.trim_end(), self.eol, &self.source[line..all.start]))
            } else {
                (all.start, left)
            };
            let start = format!("{left}{tail}{}{gap}{outer}{next}", self.eol);
            // Number 10 is wider than 9, and what is in the item moves with it.
            let width = next.len() - if is_task(&next[next.len().saturating_sub(4)..]) { 4 } else { 0 };
            let rest = end..self.end(self.last_of(block, depth)).max(end);
            let column = mark.end - self.line_start(mark.start);
            let rest_text = self.shift(rest.clone(), column, width as isize - mark.len() as isize);
            return self.change(from..rest.end, format!("{start}{right}{rest_text}"), start.len());
        }

        let gap = format!("{}{}{}{lead}", self.eol, lead.trim_end(), self.eol);
        if at_start && from == to {
            // The empty paragraph is above.
            let at = self.mark_start(block);
            return self.change(at..at, gap, 0);
        }
        let start = format!("{left}{tail}{gap}");
        let below = if self.is_heading(block) && self.touches_below(end) {
            format!("{}{}", self.eol, lead.trim_end())
        } else {
            String::new()
        };
        self.change(all.start..end, format!("{start}{right}{below}"), start.len())
    }

    /// Whether a list starts with this block, right below text, which would go on with the mark of
    /// an empty item.
    fn is_below_text(&self, block: usize, depth: usize) -> bool {
        let Some(above) = block.checked_sub(1).map(|above| &self.blocks[above]) else {
            return false;
        };
        matches!(above.kind, Kind::Paragraph(_))
            && !matches!(above.containers.get(depth), Some(Container::Item { .. }))
            && self.levels(block).is_some_and(|levels| self.touches_above(levels[depth].start))
    }

    /// The mark for the item after one.
    fn next_mark(&self, first: usize, mark: &Range<usize>) -> String {
        let text = &self.source[mark.start..self.mark_start(first).max(mark.end)];
        let next = list_marker(text).map(|(next, _)| next);
        next.unwrap_or_else(|| format!("{} ", text.trim_end()))
    }

    /// What Backspace does at the start of a block.
    pub fn backspace(&self, block: usize) -> Option<Change> {
        self.target(block)?;
        if self.is_heading(block) {
            return self.to_paragraph(block);
        }
        match self.blocks[block].containers.last() {
            Some(Container::Item { marker: Some(_) }) if self.item(block).is_some() => self.leave_item(block),
            Some(Container::Quote(_)) => self.leave_quote(block),
            _ => self.join_above(block),
        }
    }

    fn to_paragraph(&self, block: usize) -> Option<Change> {
        let target = self.target(block)?;
        let (mark, end, lead) = (self.mark_start(block), self.end(block), self.lead_of(block));
        let text =
            settle_start(target.raw().trim_end_matches(BLANK), &target.place().paragraph(quotes(&self.blocks[block])));
        // The mark of its own item can be on the line above.
        let is_first = matches!(self.blocks[block].containers.last(), Some(Container::Item { marker: Some(_) }));
        let is_split = is_first && self.levels(block)?.last().is_some_and(Range::is_empty);
        let (from, above) = if is_split { (mark, String::new()) } else { self.apart(mark, &lead) };
        let below = if self.touches_below(end) { format!("{}{}", self.eol, lead.trim_end()) } else { String::new() };
        let start = above.len();
        self.change(from..end, format!("{above}{text}{below}"), start)
    }

    fn leave_item(&self, block: usize) -> Option<Change> {
        let depth = self.item(block)?;
        let first = self.first_of(block, depth);
        if depth > 0 && matches!(self.blocks[block].containers[depth - 1], Container::Item { .. }) {
            let is_list = !matches!(
                self.blocks[self.first_of(first, depth - 1)].containers[depth - 1],
                Container::Item { marker: Some(Marker::Footnote(_)) }
            );
            if is_list && first == block {
                let at = self.target(block)?.all().start;
                let change = self.move_items(block, block, at..at, false);
                if change.is_some() {
                    return change;
                }
            }
        }
        let (target, end) = (self.target(block)?, self.end(block));
        let lead = self.lead(first, depth);
        let levels = self.levels(first)?;
        let has_no_text = |outer: usize| {
            matches!(self.blocks[first].containers[outer], Container::Item { marker: Some(_) })
                && levels[outer].is_empty()
        };
        // An empty item ends at an empty line, so nothing after that can be in it.
        if levels[depth].is_empty() || (depth > 0 && has_no_text(depth - 1)) {
            return None;
        }
        // Another paragraph of the item has no mark of its own.
        let start = if first == block { self.levels(first)?[depth].start } else { target.all().start };
        let column = self.levels(first)?[depth].end - self.line_start(self.levels(first)?[depth].start);
        let (range, above) = match self.apart(start, &lead) {
            (at, above) if first == block || !above.is_empty() => (at, above),
            _ => (self.line_start(start), lead.clone()),
        };
        let mark = self.mark_start(block);
        let text = if self.is_heading(block) {
            self.source[mark..end].to_string()
        } else {
            let raw = self.relead(target.raw(), block, &lead);
            settle_start(&raw, target.place())
        };
        let caret = above.len() + target.all().start - mark;
        let last = if first == block { self.end(self.last_of(block, depth)).max(end) } else { end };
        let width = self.levels(first)?[depth].len() as isize;
        let mut rest = self.shift(end..last, column, -width);
        let gap = format!("{}{}", self.eol, lead.trim_end());
        if !rest.is_empty() && self.touches_below(end) {
            rest = format!("{gap}{rest}");
        }
        let below = if self.touches_below(last) { gap } else { String::new() };
        self.change(range..last, format!("{above}{text}{rest}{below}"), caret)
    }

    /// The lines of the alert that a block is in.
    pub fn alert_of(&self, block: usize) -> Option<Range<usize>> {
        let is_in = |block: &Block| matches!(block.containers.first(), Some(Container::Quote(Some(_))));
        let is_title = |block: &Block| matches!(block.kind, Kind::AlertTitle(_)) && block.containers.len() == 1;
        self.blocks.get(block).filter(|block| is_in(block))?;
        let title = self.blocks[..=block].iter().rposition(is_title)?;
        let below = self.blocks[title + 1..].iter().take_while(|block| is_in(block) && !is_title(block)).count();
        Some(self.line_start(self.blocks[title].src.start)..self.end(title + below))
    }

    /// The `>` of the line with the kind of an alert, such as `> [!TIP]`. It can be the first line of an item.
    fn alert_mark(&self, title: usize) -> Option<usize> {
        let line = self.line_start(self.blocks[title].src.start);
        let kind = line + self.source[line..].find("[!")?;
        Some(line + self.source[line..kind].rfind('>')?)
    }

    /// Takes away the first thing in an item, from its mark at `mark` to `end`. An item can't start with an
    /// empty line and go on after another one, so what comes next in it goes to where that was, in the first
    /// way in which the rest of the document reads as before.
    fn without_first(&self, title: usize, mark: usize, end: usize) -> Change {
        let plain = Change { range: mark..end, ..Default::default() };
        let mut above = end;
        let start = loop {
            let Some(start) = self.next_line(above) else { return plain };
            if !is_empty_line(&self.source[start..self.line_end(start)]) {
                break start;
            }
            above = self.line_end(start);
        };
        let lead = alert_title(self.source, mark).map_or(String::new(), |(_, lead)| lead);
        let lead = lead.strip_suffix("> ").unwrap_or(&lead);
        let line = &self.source[start..];
        let inside = line.strip_prefix(lead).map(|text| self.source.len() - text.len());
        let letters = line.strip_prefix(lead.trim_end()).map(|text| {
            self.source.len() - text.trim_start_matches([' ', '\t']).len()
        });
        let to = |end: usize, text: &str| Change { range: mark..end, text: text.to_string(), ..Default::default() };
        let ways = [
            inside.map(|end| to(end, "")),
            letters.map(|end| to(end, "")),
            // Such as `- ---`, which would be a line across the page.
            Some(to(above, "")),
            // Or `- [ ] a`, which would be a task.
            letters.map(|end| to(end, "\\")),
        ];
        // An item gets an empty paragraph for its mark if what is first in it isn't shown.
        let is_shown = |block: &&Block| !matches!(&block.kind, Kind::Paragraph(rich) if rich.text.is_empty());
        let looks = |block: &Block| {
            let text = match &block.kind {
                Kind::Paragraph(rich) | Kind::Heading { text: rich, .. } => rich.text.clone(),
                Kind::Code { text, .. } => text.clone(),
                _ => String::new(),
            };
            (std::mem::discriminant(&block.kind), block.containers.len(), text)
        };
        let alert = self.blocks[title].src.start;
        let now = parse_with(self.source, self.syntax).blocks;
        let now: Vec<_> = now.iter().filter(|block| block.src.start != alert).filter(is_shown).map(looks).collect();
        let reads_the_same = |change: &Change| {
            let mut source = self.source.to_string();
            source.replace_range(change.range.clone(), &change.text);
            parse_with(&source, self.syntax).blocks.iter().filter(is_shown).map(looks).eq(now.iter().cloned())
        };
        ways.into_iter().flatten().find(reads_the_same).unwrap_or(plain)
    }

    /// Takes an alert away that has only its title. What isn't shown in it stays.
    fn without_alert(&self, title: usize) -> Option<Change> {
        if !is_empty_alert(self.blocks, title) {
            return None;
        }
        let mark = self.alert_mark(title)?;
        let (line, mut end) = (self.line_start(mark), self.line_end(mark));
        let next = |end| self.next_line(end).map(|start| start..self.line_end(start));
        let is_quote = |line: &Range<usize>| {
            let text = &self.source[line.clone()];
            is_empty_line(text) && text.contains('>')
        };
        while let Some(empty) = next(end).filter(is_quote) {
            end = empty.end;
        }
        if line < mark {
            // The marks before it are of something that stays.
            let around = self.blocks[title].containers.iter().rev().nth(1);
            let is_first = !self.source[line..mark].trim().is_empty();
            if is_first && !matches!(around, None | Some(Container::Quote(_))) {
                return Some(self.without_first(title, mark, end));
            }
            return Some(Change { range: mark..end, ..Default::default() });
        }
        if !self.touches_above(mark) {
            // The empty lines above it are enough.
            while let Some(blank) = next(end).filter(|line| self.source[line.clone()].trim().is_empty()) {
                if self.next_line(blank.end).is_none() {
                    break;
                }
                end = blank.end;
            }
        }
        Some(Change { range: line..self.next_line(end).unwrap_or(end), ..Default::default() })
    }

    /// The first text of an alert goes out of it, to above it. If that is all, the alert goes too.
    fn leave_alert(&self, block: usize) -> Option<Change> {
        let title = block.checked_sub(1).filter(|title| matches!(self.blocks[*title].kind, Kind::AlertTitle(_)))?;
        let depth = self.blocks[block].containers.len() - 1;
        let lead = self.lead(block, depth);
        let target = self.target(block)?;
        let raw = self.relead(target.raw(), block, &lead);
        let text = settle_start(&raw, &target.place().paragraph(quotes(&self.blocks[block]) - 1));
        let start = self.alert_mark(title)?;
        let is_in = |next: &Block| next.containers.get(..=depth) == self.blocks[block].containers.get(..=depth);
        let Some(next) =
            self.blocks.get(block + 1).filter(|next| is_in(next) && !matches!(next.kind, Kind::AlertTitle(_)))
        else {
            let end = self.end(block);
            let below =
                if self.touches_below(end) { format!("{}{}", self.eol, lead.trim_end()) } else { String::new() };
            let hidden = self.hidden(title, block, &lead);
            return self.change(start..end, format!("{text}{hidden}{below}"), 0);
        };
        let end = self.line_start(next.src.start);
        let kept = &self.source[start..self.line_end(start)];
        let gap = format!("{0}{1}{0}{lead}", self.eol, lead.trim_end());
        // What isn't shown stays in the alert.
        let hidden = |from: usize, to: usize| {
            let lines = &self.source[from..to.max(from)];
            let empty: usize = lines.split_inclusive('\n').take_while(|line| is_empty_line(line)).map(str::len).sum();
            &lines[empty..]
        };
        let above =
            hidden(self.next_line(self.end(title)).unwrap_or(end).min(end), self.line_start(self.mark_start(block)));
        let below = hidden(self.next_line(self.end(block)).unwrap_or(end).min(end), end);
        self.change(start..end, format!("{text}{gap}{kept}{}{above}{below}", self.eol), 0)
    }

    /// What isn't shown between some blocks, such as comments and the addresses of links, to be put
    /// below text with this lead.
    fn hidden(&self, from: usize, to: usize, lead: &str) -> String {
        let mut out = String::new();
        for block in from..to {
            let (start, end) = (self.end(block), self.line_start(self.mark_start(block + 1)));
            let lines: Vec<&str> = self.source.get(start..end).unwrap_or("").lines().skip(1).collect();
            let is_blank = |line: &&str| {
                // Marks of items that are empty, or whose text is further down, don't count.
                line.split([' ', '\t', '>', '[', ']', 'x', 'X']).all(|part| {
                    let digits = part.len() - part.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                    matches!((&part[digits..], digits), ("" | "-" | "+" | "*", 0) | ("." | ")", 1..))
                })
            };
            let Some(first) = lines.iter().position(|line| !is_blank(line)) else { continue };
            let last = lines.iter().rposition(|line| !is_blank(line)).unwrap_or(first);
            let lines = &lines[first..=last];
            let spaces = |line: &&str| line.len() - line.trim_start_matches(' ').len();
            let least = lines.iter().filter(|line| !line.trim().is_empty()).map(spaces).min().unwrap_or(0);
            // Further to the right than the text above, it would be code.
            let less = if least > lead.len() + 3 { least - lead.len() } else { 0 };
            out += self.eol;
            out += lead.trim_end();
            for line in lines {
                out += self.eol;
                out += line.get(less..).unwrap_or("");
            }
        }
        out
    }

    fn leave_quote(&self, block: usize) -> Option<Change> {
        if let Some(change) = self.leave_alert(block) {
            return Some(change);
        }
        let depth = self.blocks[block].containers.len() - 1;
        let target = self.target(block)?;
        let mark = self.levels(block)?[depth].clone();
        let lead = self.lead(block, depth);
        let raw = self.relead(target.raw(), block, &lead);
        let text = settle_start(&raw, &target.place().paragraph(quotes(&self.blocks[block]) - 1));
        let (mut from, mut above) = self.apart(mark.start, &lead);
        if text.is_empty()
            && let Some(line) = self.line_above(from)
            && self.source[line.clone()].strip_prefix(&lead).is_some_and(|line| line.trim() == ">")
        {
            // The line that kept this one apart from the text above is no longer in the quote.
            (from, above) = (line.start, format!("{}{}{lead}", lead.trim_end(), self.eol));
        }
        let caret = above.len();
        let end = self.end(block);
        let below = if self.touches_below(end) { format!("{}{}", self.eol, lead.trim_end()) } else { String::new() };
        self.change(from..end, format!("{above}{text}{below}"), caret)
    }

    fn join_above(&self, block: usize) -> Option<Change> {
        let above = block.checked_sub(1)?;
        let start = self.target(block)?.all().start;
        if let Some(rule) = self.without_rule(above).or_else(|| self.without_alert(above)) {
            let caret = (start + rule.text.len()).saturating_sub(rule.range.len());
            return Some(Change { select: caret..caret, ..rule });
        }
        self.join(above, block)
    }

    /// Takes a line between blocks away, which leaves an empty one.
    fn without_rule(&self, index: usize) -> Option<Change> {
        let block = self.blocks.get(index).filter(|block| block.kind == Kind::Rule)?;
        let len = self.source[block.src.clone()].trim_end().len();
        let mut change = Change { range: block.src.start..block.src.start + len, ..Default::default() };
        if index > 0 && !self.blocks[index - 1].containers.is_empty() && block.containers.is_empty() {
            (change.range.end, change.text) = self.pulled_left(index, change.range.end);
        }
        Some(change)
    }

    /// Puts the text of a block after that of the one above.
    fn join(&self, above: usize, block: usize) -> Option<Change> {
        let end = self.rich(self.target(above).map(|_| above)?).text.len();
        self.target(block)?;
        let start = Point { block, offset: 0 };
        self.replace(Point { block: above, offset: end }, start, "")
    }

    /// What Delete does at the end of a block.
    pub fn delete_after(&self, block: usize) -> Option<Change> {
        let below = block + 1;
        let caret = self.target(block)?.all();
        if let Some(rule) = self.without_rule(below).or_else(|| self.without_alert(below)) {
            return Some(Change { select: caret.end..caret.end, ..rule });
        }
        let next = self.target(below)?;
        let is_plain = !self.is_heading(block) && self.starts_line(caret.start);
        let (own, others) = (&self.blocks[block].containers, &self.blocks[below].containers);
        if self.rich(block).text.is_empty() && is_plain && own.len() <= others.len() {
            // An empty paragraph goes away, and the next one stays what it is.
            let line = self.line_start(caret.start);
            let has_hidden = !self.hidden(block, below, "").is_empty();
            let end =
                if has_hidden { self.next_line(self.line_end(line))? } else { self.line_start(self.mark_start(below)) };
            let range = line..end;
            let caret = next.all().start - range.len();
            return Some(Change { range, text: String::new(), select: caret..caret });
        }
        self.join(block, below)
    }

    /// Puts `new` in place of a selection. What is left of the last block goes after what is left
    /// of the first one.
    pub fn replace(&self, from: Point, to: Point, new: &str) -> Option<Change> {
        let (mut first, last) = (self.target(from.block)?, self.target(to.block)?);
        if from.block == to.block {
            if from == to {
                let at = first.to_source(from.offset, true);
                return Some(first.insert(at..at, new));
            }
            if new.is_empty() {
                return Some(first.delete(from.offset..to.offset));
            }
            return Some(first.insert(first.to_source(from.offset, false)..first.to_source(to.offset, true), new));
        }
        let left = first.halves(from.offset, from.offset).0;
        let right = last.halves(to.offset, to.offset).1;
        first.refer_to(&last);
        let lead = self.lead_of(from.block);
        let right = if self.is_one_line(from.block) {
            self.one_line(&right, to.block)
        } else {
            self.relead(&right, to.block, &lead)
        };
        // Spaces at the start would do nothing, or make it code.
        let is_start = left.trim().is_empty() && new.is_empty();
        let (left, right) = if is_start { ("", right.trim_start_matches(BLANK)) } else { (&left[..], &right[..]) };
        let (before, after) = (&self.rich(from.block).text, &self.rich(to.block).text);
        let (before, after) = (&before[..from.offset.min(before.len())], &after[to.offset.min(after.len())..]);
        // Not with a line break, which went too.
        let after = after.trim_start_matches('\n');
        let (raw, caret) = self.joined(&first, (left, before), new, (right, after));
        let (mut raw, mut caret) = first.settle(&raw, caret..caret);
        let all = first.all();
        if self.item(from.block).is_some() && all.start == first.content().start && is_task(raw.trim_start()) {
            // Text is not a task because it comes after a mark.
            let at = raw.len() - raw.trim_start().len();
            raw.replace_range(..at, "\\");
            let moved = |place: usize| if place <= at { 0 } else { place + 1 - at };
            caret = moved(caret.start)..moved(caret.end);
        }
        let tail = &self.source[all.end..self.end(from.block)];
        let has_mark = matches!(self.blocks[from.block].containers.last(), Some(Container::Item { marker: Some(_) }));
        if has_mark && self.source[..all.start].ends_with(['-', '+', '*', '.', ')', ':']) && !raw.starts_with(BLANK) {
            // The mark of an empty item needs no space, but one with text does.
            raw.insert(0, ' ');
            caret = caret.start + 1..caret.end + 1;
        }
        // The line below a heading would be a line across the page without text.
        let tail = if raw.trim().is_empty() && self.is_heading(from.block) { "" } else { tail };
        let hidden = self.hidden(from.block, to.block, &lead);

        // What is left of the item of the last block goes to where its text went.
        let end = self.end(to.block);
        let level =
            (0..self.blocks[to.block].containers.len()).find(|depth| self.has_other_item(from.block, to.block, *depth));
        let last = level.map_or(to.block, |depth| self.last_of(to.block, depth));
        let mut rest = end..self.end(last).max(end);
        let mut moved = String::new();
        if let Some(depth) = level.filter(|_| !rest.is_empty()) {
            let old = self.lead(self.first_of(to.block, depth), depth + 1);
            moved = Self::carry(&self.source[rest.clone()], quotes(&self.blocks[to.block]), &old, &lead);
        }
        // The mark of an item right below, if it is one, and whether the item is empty.
        let mark_of = |next: usize| {
            let depth = self
                .blocks
                .get(next)?
                .containers
                .iter()
                .position(|container| matches!(container, Container::Item { .. }))?;
            let mark = self.levels(next)?.into_iter().skip(depth).find(|level| !level.is_empty())?;
            let is_empty = self.source[mark.end..self.line_end(mark.start)].trim().is_empty();
            (quotes(&self.blocks[next]) == quotes(&self.blocks[from.block])).then_some((mark, is_empty))
        };
        let stays_in_list = |next: usize| {
            let (Some((mark, is_empty)), true) = (mark_of(next), self.item(from.block).is_some()) else {
                return false;
            };
            let first = self.first_of(from.block, self.blocks[from.block].containers.len() - 1);
            let own = self.levels(first).and_then(|levels| levels.last().cloned()).unwrap_or(0..0);
            // Next to it, or in it as something that can follow text directly.
            mark.start - self.line_start(mark.start) < own.end - self.line_start(own.start)
                || (self.source[mark.start..].starts_with(['-', '*', '+']) && !is_empty)
        };
        // What follows a paragraph directly can still follow it, if it is in the same place.
        let same =
            !self.is_heading(to.block) && self.item(to.block).is_none() && self.are_in_the_same(from.block, to.block);
        let below = if self.touches_below(end) && (!hidden.is_empty() || (!same && !stays_in_list(to.block + 1))) {
            format!("{}{}", self.eol, lead.trim_end())
        } else {
            String::new()
        };
        let gap = format!("{}{}", self.eol, lead.trim_end());
        if !rest.is_empty() {
            // An item can follow another one directly, but not always text.
            let is_text = level.is_none_or(|depth| self.blocks[last].containers.len() <= depth + 1);
            let is_apart =
                if is_text { !stays_in_list(last + 1) } else { mark_of(last + 1).is_none_or(|(_, is_empty)| is_empty) };
            if is_apart && self.touches_below(rest.end) {
                moved += &gap;
            }
        }
        if self.item(from.block).is_some() || !rest.is_empty() {
            let (end, text) = self.pulled_left(last, rest.end);
            moved += &text;
            rest.end = end;
        }
        self.change(all.start..rest.end, format!("{raw}{tail}{hidden}{below}{moved}"), caret.end)
    }

    /// Whether a block is in an item at a level that another one isn't in.
    fn has_other_item(&self, from: usize, block: usize, depth: usize) -> bool {
        let is_item = |block: usize| matches!(self.blocks[block].containers.get(depth), Some(Container::Item { .. }));
        is_item(block) && !(is_item(from) && self.first_of(from, depth) == self.first_of(block, depth))
    }

    /// Lines that go to another place: `old` and `new` are what text starts with there.
    fn carry(lines: &str, count: usize, old: &str, new: &str) -> String {
        let (old_width, new_quote) = (old.len() - quote_len(old), &new[..quote_len(new)]);
        let by = (new.len() - new_quote.len()) as isize - old_width as isize;
        let mut out = String::new();
        for (index, line) in lines.split_inclusive('\n').enumerate() {
            if index == 0 {
                // Only the end of the line that the text was on.
                out += line;
                continue;
            }
            let text = line.trim_end_matches(['\r', '\n']);
            let mut rest = text;
            for _ in 0..count {
                let Some(inner) = rest.trim_start_matches(BLANK).strip_prefix('>') else {
                    break;
                };
                rest = inner.strip_prefix(' ').unwrap_or(inner);
            }
            if rest.trim_matches(BLANK).is_empty() {
                out += new_quote.trim_end();
            } else {
                let spaces = rest.len() - rest.trim_start_matches(' ').len();
                out += new_quote;
                out.extend(std::iter::repeat_n(' ', spaces.saturating_add_signed(by)));
                out += &rest[spaces..];
            }
            out += &line[text.len()..];
        }
        out
    }

    /// A paragraph can start with spaces, which would put it in a list that is now above it.
    /// Returns what comes after a block without them, and where that ends.
    fn pulled_left(&self, block: usize, end: usize) -> (usize, String) {
        let start =
            self.blocks.get(block + 1).filter(|next| next.containers.is_empty()).map(|_| self.mark_start(block + 1));
        match start {
            Some(start) if start >= end && self.source[end..start].trim().is_empty() => {
                (start, self.source[end..self.line_start(start).max(end)].to_string())
            }
            _ => (end, String::new()),
        }
    }

    /// Joins two pieces of markdown, without the marks between them that now do nothing. `before`
    /// and `after` are what they show.
    fn joined(&self, target: &Target, left: (&str, &str), new: &str, right: (&str, &str)) -> (String, usize) {
        let ((left, before), (right, after)) = (left, right);
        let caret = left.len() + new.len();
        if !new.is_empty() {
            let letters = |text: &str| straight(text).split_whitespace().collect::<String>();
            let is_right = |new_text: &str| {
                let now = target.shown(&settle(&format!("{left}{new_text}{right}"), 0..0, target.place()).0);
                now.is_some_and(|now| letters(&now) == letters(&format!("{before}{new}{after}")))
            };
            if let Some(text) = as_letter(left, new, right)
                && !is_right(new)
                && is_right(&text)
            {
                return (format!("{left}{text}{right}"), left.len() + text.len());
            }
            return (format!("{left}{new}{right}"), caret);
        }
        for mark in ["***", "**", "~~", "==", "*", "_", "`"] {
            if let (Some(left), Some(right)) = (left.strip_suffix(mark), right.strip_prefix(mark))
                && shows(target, &format!("{left}{right}"), before, after)
            {
                return (format!("{left}{right}"), left.len());
            }
        }
        let (left, right) = meet(target, (left, before), (right, after));
        (format!("{left}{right}"), left.len())
    }

    /// What Tab does, or Shift+Tab if not `inward`: moves the items in the selection.
    pub fn indent(&self, from: Point, to: Point, inward: bool) -> Option<Change> {
        let place = |point: Point| Some(self.target(point.block)?.to_source(point.offset, true));
        let select = place(from)?..place(to)?;
        self.move_items(from.block, to.block, select, inward)
    }

    fn move_items(&self, from: usize, to: usize, select: Range<usize>, inward: bool) -> Option<Change> {
        let depth = self.item(from)?;
        let first = self.first_of(from, depth);
        let inside = |block: &Block| block.containers.len() > depth;
        if !self.blocks[first..=to].iter().all(inside) {
            return None;
        }
        let last = self.last_of(to, depth);
        let mark = self.levels(first)?[depth].clone();
        if mark.is_empty() || !self.starts_line(mark.start) {
            return None;
        }
        let line = self.line_start(mark.start);
        let column = mark.start - line;
        let rest = &self.source[mark.end..];
        let task = if is_task(rest) { &rest[..4] } else { "" };
        let level_of = |block: usize, depth: usize| {
            let first = self.first_of(block, depth);
            let mark = self.levels(first)?.get(depth)?.clone();
            let next = self.next_mark(first, &mark);
            let next =
                if is_task(&next[next.len().saturating_sub(4)..]) { next[..next.len() - 4].to_string() } else { next };
            let is_note =
                matches!(self.blocks[first].containers[depth], Container::Item { marker: Some(Marker::Footnote(_)) });
            (!mark.is_empty() && !is_note).then(|| (mark.start - self.line_start(mark.start), mark.len(), next))
        };
        let (to_column, new_mark) = if inward {
            let above = first.checked_sub(1).filter(|above| inside(&self.blocks[*above]))?;
            let same = matches!(self.blocks[above].containers[depth], Container::Item { .. });
            // Something that isn't shown, such as an empty quote, can end a list too.
            let between = &self.source[self.end(above).min(line)..line];
            let same = same && (!between.contains('>') || quotes(&self.blocks[first]) > 0);
            // An empty item has nothing to put another one below.
            let is_empty = self.target(above).is_some_and(|target| target.raw().trim().is_empty());
            let is_own = self.blocks[above].containers.len() == depth + 1;
            let is_open = !is_empty || !(is_own || between.matches('\n').count() > 1);
            let (at, width, _) = level_of(above, depth).filter(|_| same && is_open)?;
            let own = &self.source[mark.clone()];
            let digits = own.len() - own.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let nested = self.blocks[above].containers.get(depth + 1);
            let new = match nested {
                Some(Container::Item { .. }) if digits > 0 => level_of(above, depth + 1)?.2,
                // Only a list that starts with 1 can follow text directly.
                _ if digits > 0 => format!("1{}", &own[digits..]),
                _ => own.to_string(),
            };
            (at + width, new)
        } else {
            let outer = depth.checked_sub(1)?;
            if !matches!(self.blocks[first].containers[outer], Container::Item { .. }) {
                return None;
            }
            let (at, _, next) = level_of(first, outer)?;
            (at, next)
        };
        let new_mark = if new_mark.ends_with(BLANK) { new_mark } else { format!("{new_mark} ") };
        let start = if to_column >= column {
            format!("{}{}", &self.source[line..mark.start], " ".repeat(to_column - column))
        } else if self.source[line + to_column..mark.start].trim_matches(BLANK).is_empty() {
            self.source[line..line + to_column].to_string()
        } else {
            return None;
        };
        let end = self.end(last);
        let first_end = self.line_end(mark.start);
        let text = self.source.get(mark.end + task.len()..first_end).unwrap_or("");
        let mut out = format!("{start}{new_mark}{task}{text}");
        let old_column = column + mark.len();
        let by = (to_column + new_mark.len()) as isize - old_column as isize;
        let head = out.len();
        // The other items that move keep their marks, which are further to the left than their text.
        let is_one = self.last_of(first, depth) >= last;
        let by = if is_one { by } else { to_column as isize - column as isize };
        let old_column = if is_one { old_column } else { column };
        let rest = self.shift(first_end..end, old_column, by);
        out += &rest;
        let moved = |at: usize| {
            if at <= first_end {
                return line + head - (first_end - at).min(text.len());
            }
            // Lines keep their ends, so count from those.
            let after = self.line_end(at);
            line + out.len() - self.shift(after..end, old_column, by).len() - (after - at)
        };
        let select = moved(select.start)..moved(select.end);
        Some(tighten(self.source, Change { range: line..end, text: out, select }))
    }

    /// Starts a new line in the same paragraph.
    pub fn line_break(&self, from: Point, to: Point) -> Option<Change> {
        if self.is_heading(from.block) || from.block != to.block {
            return None;
        }
        let target = self.target(from.block)?;
        let before = &self.rich(from.block).text[..from.offset.min(self.rich(from.block).text.len())];
        if from.offset == 0 || before.ends_with('\n') {
            return if from.offset == 0 { None } else { self.replace(from, to, "<br>") };
        }
        let (left, right) = target.halves(from.offset, to.offset);
        let (left, lead) = (left.trim_end_matches(BLANK), self.lead_of(from.block));
        let raw = format!("{left}  {}{lead}{}", self.eol, right.trim_start_matches(BLANK));
        let caret = left.len() + 2 + self.eol.len() + lead.len();
        let (raw, caret) = target.settle(&raw, caret..caret);
        let caret = caret.end;
        self.change(target.all(), raw, caret)
    }

    /// Puts markdown from elsewhere in place of a selection in one block.
    pub fn paste(&self, from: Point, to: Point, text: &str) -> Option<Change> {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = text.trim_matches('\n');
        let block = from.block;
        let target = self.target(block)?;
        let is_plain = |text: &str| {
            let blocks = parse_with(text, self.syntax).blocks;
            matches!(&blocks[..], [Block { kind: Kind::Paragraph(rich), containers, .. }] if containers.is_empty() && !rich.pieces.is_empty())
        };
        let own = &self.rich(block).text;
        let is_all = from.offset == 0 && to.offset >= own.len() && !self.is_heading(block);
        if !text.contains('\n') {
            if is_all && !is_plain(text) {
                return self.change(target.all(), text.to_string(), text.len());
            }
            return self.replace(from, to, text);
        }
        // Without empty lines, each line of plain text is a paragraph.
        let mut text = if !text.contains("\n\n") && is_plain(text) && text.lines().all(is_plain) {
            text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n\n")
        } else {
            text.to_string()
        };
        // Code that doesn't end would go on until the end of the document.
        let ends = |text: &str| {
            let last = parse_with(&format!("{text}\n\nx"), self.syntax).blocks.pop();
            last.is_some_and(|last| matches!(last.kind, Kind::Paragraph(rich) if rich.text == "x"))
        };
        for fence in ["```", "~~~"] {
            if !ends(&text) && ends(&format!("{text}\n{fence}")) {
                text = format!("{text}\n{fence}");
            }
        }
        let blocks = parse_with(&text, self.syntax).blocks;
        let is_text = |block: Option<&Block>| {
            block.is_some_and(|block| matches!(block.kind, Kind::Paragraph(_)) && block.containers.is_empty())
        };
        let (left, right) = target.halves(from.offset, to.offset);
        let is_list = |block: Option<&Block>| {
            block.is_some_and(|block| matches!(block.containers.first(), Some(Container::Item { marker: Some(_) })))
        };
        let quoted = quotes(&self.blocks[block]);
        // Items go into the list that the caret is in.
        let depth = self.item(block).filter(|_| is_list(blocks.first()));
        let lead = depth.map_or_else(|| self.lead_of(block), |depth| self.lead(self.first_of(block, depth), depth));
        let gap = format!("{}{}{}{lead}", self.eol, lead.trim_end(), self.eol);
        let before = match depth {
            _ if left.trim().is_empty() || is_text(blocks.first()) => String::new(),
            Some(_) => format!("{}{lead}", self.eol),
            None => gap.clone(),
        };
        let end = self.end(block);
        let glued = is_text(blocks.last());
        let right = if glued { right } else { right.trim_matches(BLANK).to_string() };
        let body: Vec<_> = text.lines().map(str::to_string).collect();
        let shown = |raw: &str| target.shown(raw).unwrap_or_default();
        let left = if is_text(blocks.first()) && !left.is_empty() {
            meet(&target, (&left, &own[..from.offset.min(own.len())]), (&body[0], &shown(&body[0]))).0
        } else {
            left
        };
        let right = if glued && !right.is_empty() {
            let last = &body[body.len() - 1];
            meet(&target, (last, &shown(last)), (&right, &own[to.offset.min(own.len())..])).1
        } else if depth.is_some() && is_task(&right) {
            format!("\\{right}")
        } else {
            right
        };
        let marks = depth.and_then(|depth| {
            let first = self.first_of(block, depth);
            let mark = self.levels(first)?[depth].clone();
            let whole = self.source[mark.start..self.mark_start(first).max(mark.end)].to_string();
            (!mark.is_empty()).then(|| (first, whole, self.next_mark(first, &mark), mark))
        });
        let after = match &marks {
            _ if glued || right.is_empty() => String::new(),
            // The rest of the item is an item again.
            Some((first, own, ..)) if *first == block && left.trim().is_empty() => {
                format!("{}{lead}{own}", self.eol)
            }
            Some((_, _, next, _)) => format!("{}{lead}{next}", self.eol),
            None => gap,
        };
        let tail = &self.source[target.all().end..end];
        let left = if before.is_empty() { left } else { left.trim_end_matches(BLANK).to_string() };
        let mut out = format!("{left}{}{before}", if before.is_empty() { "" } else { tail });
        for (index, line) in body.iter().enumerate() {
            if index > 0 {
                out += self.eol;
                out += if line.trim().is_empty() { lead.trim_end() } else { &lead };
            }
            out += line;
        }
        // Something that isn't text takes the place of a heading or a task that has none yet.
        let start = if left.trim().is_empty() && !is_text(blocks.first()) {
            let mark = self
                .levels(block)
                .and_then(|levels| levels.last().filter(|mark| !mark.is_empty()).map(|mark| mark.end));
            match &marks {
                // Items take the place of the one that the caret is in.
                Some((first, .., mark)) if *first == block => mark.start,
                _ if mark.is_some() => mark.unwrap_or_default(),
                _ => {
                    let start = if self.is_heading(block) { self.mark_start(block) } else { target.all().start };
                    // With a few spaces before it, this could be code.
                    let line = &self.source[self.line_start(start)..start];
                    if self.item(block).is_some() { start } else { start - (line.len() - quote_len(line)) }
                }
            }
        } else {
            target.all().start
        };
        let caret = out.len();
        out += &after;
        out += &if glued { right } else { settle_start(&right, &target.place().paragraph(quoted)) };
        let is_new = depth.is_none() && (!glued || self.is_heading(block));
        let below = is_new && self.touches_below(end);
        if below {
            out += &format!("{}{}", self.eol, lead.trim_end());
        }
        let mut end = end;
        if is_list(blocks.last()) || blocks.last().is_some_and(|last| !last.containers.is_empty()) {
            let (to, text) = self.pulled_left(block, end);
            out += &text;
            end = to;
        }
        self.change(start..end, out, caret)
    }

    /// Adds or removes marks around the selected text of each block.
    pub fn toggle_mark(&self, from: Point, to: Point, mark: &str) -> Option<Change> {
        let style = match mark {
            "**" => Style::BOLD,
            "*" => Style::ITALIC,
            "~~" => Style::STRIKE,
            _ => Style::CODE,
        };
        let parts = (from.block..=to.block).filter_map(|block| {
            let target = self.target(block)?;
            let text = &self.rich(block).text;
            let start = if block == from.block { from.offset.min(text.len()) } else { 0 };
            let end = if block == to.block { to.offset.min(text.len()) } else { text.len() };
            let covered: usize = (self.rich(block).spans.iter())
                .filter(|span| span.style.has(style))
                .map(|span| span.range.end.min(end).saturating_sub(span.range.start.max(start)))
                .sum();
            (from.block == to.block || start < end).then_some((
                target,
                start..end,
                covered == end - start && start < end,
            ))
        });
        let parts: Vec<_> = parts.collect();
        let remove = parts.iter().all(|(.., has)| *has);
        let mut out: Option<Change> = None;
        for (target, text, has) in parts {
            if from.block != to.block && has != remove {
                continue;
            }
            let at = |offset: usize, after: bool| target.to_source(offset, after);
            let place = if text.is_empty() {
                at(text.start, true)..at(text.start, true)
            } else {
                at(text.start, false)..at(text.end, true)
            };
            let change = target.toggle_mark(place, mark);
            out = Some(match out {
                None => change,
                Some(mut all) => {
                    all.text += &self.source[all.range.end..change.range.start];
                    let moved = (all.range.start + all.text.len()) as isize - change.range.start as isize;
                    all.text += &change.text;
                    all.range.end = change.range.end;
                    all.select.end = (change.select.end as isize + moved) as usize;
                    all
                }
            });
        }
        out
    }

    /// The markdown of a selection, for pasting it somewhere else.
    pub fn markdown(&self, from: Point, to: Point) -> Option<String> {
        let (first, last) = (self.target(from.block)?, self.target(to.block)?);
        if from.block == to.block {
            return Some(first.part(from.offset..to.offset));
        }
        // What both ends are in is not copied.
        let (one, other) = (&self.blocks[from.block].containers, &self.blocks[to.block].containers);
        let is_shared = |depth: &usize| match (one.get(*depth), other.get(*depth)) {
            (Some(Container::Quote(_)), Some(Container::Quote(_))) => true,
            (Some(Container::Item { .. }), Some(Container::Item { .. })) => {
                self.first_of(from.block, *depth) == self.first_of(to.block, *depth)
            }
            _ => false,
        };
        let depth = (0..one.len()).take_while(is_shared).count();
        let lead = self.lead(from.block, depth);
        let end_of = |rich: &Rich| rich.text.len();
        let head = if from.offset == 0 {
            let start = match self.levels(from.block) {
                Some(levels) if depth < levels.len() => levels[depth].start,
                _ => self.mark_start(from.block),
            };
            self.source[start..self.end(from.block)].to_string()
        } else {
            let tail = if first.is_underlined() { "" } else { &self.source[first.all().end..self.end(from.block)] };
            format!("{}{tail}", first.part(from.offset..end_of(self.rich(from.block))))
        };
        let line = self.line_start(self.mark_start(to.block)).max(self.end(from.block));
        let is_whole = to.offset >= end_of(self.rich(to.block));
        let foot = if is_whole {
            self.source[line..self.end(to.block)].to_string()
        } else {
            let start = last.all().start;
            format!("{}{}", self.source.get(line..start).unwrap_or(""), last.halves(to.offset, to.offset).0)
        };
        let text = format!("{head}{}{foot}", &self.source[self.end(from.block)..line]);
        let count = one[..depth].iter().filter(|container| matches!(container, Container::Quote(_))).count();
        Some(Self::carry(&text, count, &lead, "").trim_end().to_string())
    }

    /// Puts each of some paragraphs and headings on one line, for what works on whole lines.
    pub fn unwrap(&self, from: usize, to: usize) -> Option<Change> {
        let parts: Vec<_> = (from..=to).filter_map(|block| Some((block, self.target(block)?))).collect();
        let (range, mut text) = (self.mark_start(parts.first()?.0)..self.end(parts.last()?.0), String::new());
        let mut at = range.start;
        let mut ends = Vec::new();
        for (block, target) in &parts {
            let (mark, end) = (self.mark_start(*block), self.end(*block));
            text += &self.source[at..mark];
            if self.is_heading(*block) && !self.is_one_line(*block) {
                text += if matches!(self.blocks[*block].kind, Kind::Heading { level: 1, .. }) { "# " } else { "## " };
                text += &self.one_line(target.raw(), *block);
            } else {
                text += &self.source[mark..target.all().start];
                text += &self.one_line(target.raw(), *block);
                text += &self.source[target.all().end..end];
            }
            ends.push(text.len());
            at = end;
        }
        if text == self.source[range.clone()] {
            return None;
        }
        // The caret stays in its block, which is all that is needed there.
        let start = if parts.len() == 1 { ends[0] } else { 0 };
        let select = range.start + start..range.start + ends[ends.len() - 1];
        Some(Change { range, text, select })
    }
}
