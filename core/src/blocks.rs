//! Turning lines into headings, lists and other blocks, and back.
use std::ops::Range;

use crate::edit::{Change, list_marker};
use crate::insert::heading_level;
use crate::model::{Block, Container, Kind, Syntax, parse_with};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Bullets,
    Numbers,
    Tasks,
}

/// How new lists are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListStyle {
    /// `-`, `*` or `+`.
    pub bullet: char,
    /// What follows a number: `.` or `)`.
    pub number: char,
}

impl Default for ListStyle {
    fn default() -> Self {
        ListStyle { bullet: '-', number: '.' }
    }
}

/// A line taken apart.
#[derive(Clone, Copy)]
struct Line<'a> {
    /// Quote marks, with the space after them.
    quote: &'a str,
    indent: &'a str,
    marker: &'a str,
    text: &'a str,
    /// The line break, if there is one.
    end: &'a str,
}

impl<'a> Line<'a> {
    fn read(line: &'a str) -> Line<'a> {
        let body = line.trim_end_matches(['\r', '\n']);
        let quoted = body.len() - body.trim_start_matches([' ', '\t', '>']).len();
        let quote = body[..quoted].rfind('>').map_or(0, |last| {
            last + 1 + body[last + 1..].starts_with(' ') as usize
        });
        let rest = &body[quote..];
        let indent = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let marker = list_marker(&rest[indent..]).map_or(0, |(_, len)| len);
        Line {
            quote: &body[..quote],
            indent: &rest[..indent],
            marker: &rest[indent..indent + marker],
            text: &rest[indent + marker..],
            end: &line[body.len()..],
        }
    }

    fn is_blank(&self) -> bool {
        self.marker.is_empty() && self.text.trim().is_empty()
    }

    fn list(&self) -> Option<List> {
        match self.marker.trim_end() {
            "" => None,
            marker if marker.ends_with(']') => Some(List::Tasks),
            marker if marker.starts_with(|c: char| c.is_ascii_digit()) => Some(List::Numbers),
            _ => Some(List::Bullets),
        }
    }

    fn heading(&self) -> usize {
        if self.marker.is_empty() { heading_level(self.text) } else { 0 }
    }

    /// The text without marks that make it a heading.
    fn plain(&self) -> &'a str {
        match heading_level(self.text) {
            0 => self.text,
            level => self.text[level..].trim_start(),
        }
    }
}

fn read(lines: &str) -> Vec<Line<'_>> {
    if lines.is_empty() { vec![Line::read("")] } else { lines.split_inclusive('\n').map(Line::read).collect() }
}

/// Makes every line a heading of `level`. If they all are already, or `level` is 0, makes
/// them normal text. Skips blank lines unless there is nothing else.
pub fn set_heading(lines: &str, level: usize) -> String {
    let lines = read(lines);
    let nothing = lines.iter().all(Line::is_blank);
    let off = !nothing && lines.iter().filter(|line| !line.is_blank()).all(|line| line.heading() == level);
    let mark = if off || level == 0 { String::new() } else { format!("{} ", "#".repeat(level)) };
    let mut out = String::new();
    for (index, line) in lines.iter().enumerate() {
        if line.is_blank() && !(nothing && index == 0) {
            out += &[line.quote, line.indent, line.text, line.end].concat();
        } else {
            out += &[line.quote, &mark, line.plain(), line.end].concat();
        }
    }
    out
}

/// An item that later lines may belong to. Columns are counted from the start of the line.
struct Item {
    old_indent: usize,
    new_indent: usize,
    old_text: usize,
    new_text: usize,
    number: usize,
}

/// Makes every line an item of a list, or normal text if they all are items of it already.
/// Skips blank lines unless there is nothing else, and the further lines of an item.
pub fn set_list(lines: &str, list: List, style: ListStyle) -> String {
    let lines = read(lines);
    let marker = |number: usize| match list {
        List::Bullets => format!("{} ", style.bullet),
        List::Numbers => format!("{number}{} ", style.number),
        List::Tasks => format!("{} [ ] ", style.bullet),
    };
    if lines.iter().all(Line::is_blank) {
        let rest: String =
            lines[1..].iter().map(|line| [line.quote, line.indent, line.text, line.end].concat()).collect();
        return [lines[0].quote, lines[0].indent, &marker(1), lines[0].end, &rest].concat();
    }
    // Whether each line continues the item above it.
    let mut item = None;
    let further: Vec<bool> = lines
        .iter()
        .map(|line| {
            let indent = columns(line.indent);
            if !line.is_blank() && line.marker.is_empty() && item.is_some_and(|item| indent > item) {
                return true;
            }
            if !line.is_blank() {
                item = (!line.marker.is_empty()).then_some(indent);
            }
            false
        })
        .collect();
    let mut items = lines.iter().zip(&further).filter(|(line, further)| !line.is_blank() && !**further);
    let off = items.all(|(line, _)| line.list() == Some(list));

    let mut out = String::new();
    let mut open: Vec<Item> = Vec::new();
    for (line, further) in lines.iter().zip(further) {
        out += line.quote;
        if line.is_blank() || off {
            out += &[line.indent, line.text, line.end].concat();
            continue;
        }
        let indent = columns(line.indent);
        let write_indent = |out: &mut String, new: usize| {
            if new == indent { *out += line.indent } else { *out += &" ".repeat(new) }
        };
        if further {
            // Keep it lined up with the text of its item.
            let new = open.last().map_or(indent, |item| (indent + item.new_text).saturating_sub(item.old_text));
            write_indent(&mut out, new);
            out += &[line.text, line.end].concat();
            continue;
        }
        let mut before = None;
        while open.last().is_some_and(|item| indent < item.old_indent + 2) {
            before = open.pop();
        }
        // A nested item has to start under the text of the item it belongs to.
        let least = open.last().map_or(0, |item| item.new_text);
        let (new_indent, number) = match before {
            Some(item) => (item.new_indent, item.number + 1),
            None => (indent.max(least), 1),
        };
        let marker = if line.list() == Some(list) && list == List::Tasks {
            line.marker.to_string() // Keeps what is ticked.
        } else {
            marker(number)
        };
        write_indent(&mut out, new_indent);
        out += &[&marker, line.plain(), line.end].concat();
        // For a task, the box is part of the text.
        let width = |marker: &str| marker.find('[').unwrap_or(marker.len());
        open.push(Item {
            old_indent: indent,
            new_indent,
            old_text: indent + width(line.marker),
            new_text: new_indent + width(&marker),
            number,
        });
    }
    out
}

fn columns(indent: &str) -> usize {
    indent.chars().fold(0, |column, c| if c == '\t' { column / 4 * 4 + 4 } else { column + 1 })
}

/// How many quotes some lines are in, for `toggle_code_block`. A `>` can also be a part of code. `None` if there
/// is nothing in the lines to tell.
pub fn quotes_around(source: &str, lines: Range<usize>, syntax: Syntax) -> Option<usize> {
    // The parser doesn't see where code ends in files with only `\r` at the end of lines.
    let blocks = if source.contains('\n') {
        parse_with(source, syntax).blocks
    } else {
        parse_with(&source.replace('\r', "\n"), syntax).blocks
    };
    // An item without text has an empty paragraph for all of it.
    let is_text = |block: &&Block| !matches!(&block.kind, Kind::Paragraph(rich) if rich.text.is_empty());
    let is_here = |block: &&Block| block.src.start < lines.end && block.src.end > lines.start;
    let blocks = blocks.iter().filter(is_text).filter(is_here);
    let quotes = blocks.map(|block| block.containers.iter().filter(|one| matches!(one, Container::Quote(_))).count());
    quotes.min()
}

/// Puts lines in a code block of the language `lang`, or takes them out if they are one. If they are in
/// `quotes`, the block is too. Also returns where the caret goes: inside an empty block, otherwise after the language.
pub fn toggle_code_block(lines: &str, eol: &str, lang: &str, quotes: Option<usize>) -> (String, usize) {
    // Some can end in another way than the document.
    let all = lines.replace("\r\n", "\n");
    let all = || all.split(['\n', '\r']);
    let depth = |line| Line::read(line).quote.matches('>').count();
    // Lines with more marks have a quote in the code.
    let depth = all().map(depth).min().unwrap_or(0).min(quotes.unwrap_or(usize::MAX));
    // The marks at the start of a line, with one space, and what is after them.
    let split = |line| {
        let end = |line: &str| {
            let (last, _) = line.match_indices('>').nth(depth.checked_sub(1)?)?;
            Some(last + 1 + line[last + 1..].starts_with(' ') as usize)
        };
        str::split_at(line, end(line).unwrap_or(0))
    };
    let run = |line: &str, c: char| line.len() - line.trim_start_matches(c).len();
    let (first, rest) = lines.split_once(eol).unwrap_or((lines, ""));
    let (marks, opening) = split(first);
    if let (true, Some(c @ ('`' | '~'))) = (lines.contains(eol), opening.chars().next()) {
        let (inside, last) = rest.rsplit_once(eol).unwrap_or((marks, rest));
        let last = split(last).1;
        let len = run(opening, c);
        if len >= 3 && run(last, c) >= len && last.trim_end().chars().all(|other| other == c) {
            return (inside.to_string(), split(inside.split(eol).next().unwrap_or("")).0.len());
        }
    }
    let texts = || all().map(|line| split(line).1);
    let longest = texts().map(|text| run(text.trim_start(), '`')).max().unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    // An empty line of a quote can be without the space.
    let lead = if marks.ends_with('>') && opening.is_empty() { format!("{marks} ") } else { marks.to_string() };
    let start = lead.len() + fence.len() + lang.len();
    let is_empty = texts().all(|text| text.trim().is_empty());
    let (inside, caret) = if is_empty {
        (format!("{lead}{}", &lines[marks.len()..]), start + eol.len() + lead.len())
    } else {
        (lines.to_string(), start)
    };
    (format!("{lead}{fence}{lang}{eol}{inside}{eol}{lead}{fence}"), caret)
}

/// Puts lines in an alert such as `> [!NOTE]`, changes the kind of one, or removes it if it
/// is that kind already.
pub fn set_alert(lines: &str, label: &str, eol: &str) -> String {
    let (first, rest) = lines.split_once(eol).unwrap_or((lines, ""));
    let now = first.trim_start_matches(['>', ' ']).trim_end();
    if first.starts_with('>') && now.starts_with("[!") && now.ends_with(']') {
        if !now[2..now.len() - 1].eq_ignore_ascii_case(label) {
            return format!("> [!{label}]{eol}{rest}");
        }
        return remove_alert(lines, eol);
    }
    let quoted = lines.split(eol).filter(|line| !line.is_empty()).all(|line| line.starts_with('>'));
    let quote = |line: &str| match line {
        "" if !lines.is_empty() => ">".to_string(),
        _ if quoted && !lines.is_empty() => line.to_string(),
        _ => format!("> {line}"),
    };
    let body: Vec<_> = lines.split(eol).map(quote).collect();
    format!("> [!{label}]{eol}{}", body.join(eol))
}

/// Makes an alert of some whole lines, or changes the one that they are in.
pub fn make_alert(text: &str, lines: Range<usize>, selection: Range<usize>, label: &str, eol: &str) -> Change {
    let line_at = |at: usize| {
        let start = text[..at].rfind(['\n', '\r']).map_or(0, |found| found + 1);
        start..text[at..].find(['\n', '\r']).map_or(text.len(), |found| found + at)
    };
    let above = |start: usize| {
        let before = &text[..start];
        let before = before.strip_suffix("\r\n").or_else(|| before.strip_suffix(['\n', '\r']));
        before.map(|before| line_at(before.len()))
    };
    let below = |end: usize| {
        let len = if text[end..].starts_with("\r\n") { 2 } else { 1 };
        (end < text.len()).then(|| line_at(end + len))
    };
    let is_quote = |line: &Range<usize>| text[line.clone()].starts_with('>');
    let mut range = lines.clone();
    let (mut before, mut after) = ("", "");
    if text[lines.clone()].split(eol).all(|line| line.starts_with('>')) {
        // The kind of an alert is in the first line of the quote.
        while let Some(line) = above(range.start).filter(is_quote) {
            range.start = line.start;
        }
        while let Some(line) = below(range.end).filter(is_quote) {
            range.end = line.end;
        }
    } else {
        // Without an empty line between them, these would be one quote.
        if above(range.start).is_some_and(|line| is_quote(&line)) {
            before = eol;
        }
        if below(range.end).is_some_and(|line| !text[line].trim().is_empty()) {
            after = eol;
        }
    }
    let alert = set_alert(&text[range.clone()], label, eol);
    let start = range.start + before.len();
    // Lines only change at their start, so a place is found again from the end of its line.
    let find = |at: usize| {
        let rest = &text[at..range.end];
        let mut end = alert.len();
        for _ in 0..rest.matches(eol).count() {
            end = alert[..end].rfind(eol).unwrap_or(0);
        }
        let first = alert[..end].rfind(eol).map_or(0, |found| found + eol.len());
        start + end.saturating_sub(rest.find(eol).unwrap_or(rest.len())).max(first)
    };
    let one_line = !text[selection.clone()].contains(eol);
    let select = if one_line { find(selection.start)..find(selection.end) } else { start..start + alert.len() };
    Change { range, text: format!("{before}{alert}{after}"), select }
}

/// The text of an alert without its first line, which is only the kind, and without the `>`.
pub fn remove_alert(lines: &str, eol: &str) -> String {
    let bare = |line: &str| {
        let line = line.strip_prefix('>').unwrap_or(line);
        line.strip_prefix(' ').unwrap_or(line).to_string()
    };
    lines.split(eol).skip(1).map(bare).collect::<Vec<_>>().join(eol)
}

/// Adds `block` after `line`, with an empty line on each side where there is none. Returns
/// the text that replaces `line`, and where in it the block starts.
pub fn place(previous: &str, line: &str, next: Option<&str>, block: &str, eol: &str) -> (String, usize) {
    let blank = |line: &str| line.trim().is_empty();
    let before = match (blank(line), blank(previous)) {
        (true, true) => String::new(),
        (true, false) => eol.to_string(),
        (false, _) => format!("{line}{eol}{eol}"),
    };
    let after = if next.is_none_or(blank) { "" } else { eol };
    (format!("{before}{block}{after}"), before.len())
}

/// Where the first title is in a new table, to be typed over.
pub const TABLE_TITLE: Range<usize> = 2..10;

/// An empty table. `rows` counts the one with the titles.
pub fn new_table(columns: usize, rows: usize, eol: &str) -> String {
    let titles: Vec<String> = (1..=columns).map(|column| format!("Column {column}")).collect();
    let line = |fill: &str| {
        let cells = titles.iter().map(|title| format!(" {} |", fill.repeat(title.len())));
        format!("|{}", cells.collect::<String>())
    };
    let mut lines = vec![format!("| {} |", titles.join(" | ")), line("-")];
    lines.extend((1..rows).map(|_| line(" ")));
    lines.join(eol)
}

/// The first number that no footnote has yet.
pub fn next_footnote(text: &str) -> usize {
    let numbers = text.split("[^").skip(1).filter_map(|rest| rest.split_once(']')?.0.parse::<usize>().ok());
    numbers.max().map_or(1, |most| most.saturating_add(1))
}

/// The line breaks needed at the end of `text` before a footnote's own text.
pub fn footnote_gap(text: &str, eol: &str) -> String {
    let body = text.trim_end_matches(['\r', '\n']);
    let present = text[body.len()..].matches(eol).count();
    let last = body.rsplit('\n').next().unwrap_or("");
    let needed = if last.starts_with("[^") && last.contains("]:") { 1 } else { 2 };
    eol.repeat(needed.max(present) - present)
}
