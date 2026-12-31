//! The text between quotation marks.
use std::ops::Range;

/// Letters that belong to the mark after them, as in `f'text'`.
const PREFIXES: [&str; 12] = ["b", "br", "e", "f", "fr", "l", "n", "r", "rb", "rf", "u", "x"];

/// How many marks within others are looked at. More of them are no text that someone wrote.
const DEEPEST: usize = 16;

/// A text with its marks, and without them.
struct Pair {
    outer: Range<usize>,
    inner: Range<usize>,
}

/// How a mark ends.
struct Mark {
    close: char,
    /// How many of them, as in `"""`.
    count: usize,
}

/// The text in the innermost marks around what is selected. If all of it is selected already, it is that with its
/// marks, and then the text in the marks around those. With `has_lone`, a single quote often stands alone, as in `&'a str`.
pub fn around(text: &str, selected: Range<usize>, is_code: bool, has_lone: bool) -> Option<Range<usize>> {
    let mut pairs = Vec::new();
    let mut range = 0..text.len();
    while pairs.len() < DEEPEST {
        let Some(pair) = pair_around(text, range, &selected, is_code, has_lone) else { break };
        range = pair.inner.clone();
        pairs.push(pair);
    }
    let pair = pairs.pop().filter(|pair| !pair.inner.is_empty())?;
    Some(if pair.inner == selected { pair.outer } else { pair.inner })
}

/// The outermost marks in a range that have the selection in them.
fn pair_around(
    text: &str, range: Range<usize>, selected: &Range<usize>, is_code: bool, has_lone: bool,
) -> Option<Pair> {
    let within = &text[..range.end];
    let mut at = range.start;
    // A mark that has no end from one place on has none from a later one either.
    let mut endless: Vec<(char, usize)> = Vec::new();
    let mut is_strict = true;
    while at < selected.start {
        let c = within[at..].chars().next()?;
        if c == '\\' && is_code {
            at += 1 + within[at + 1..].chars().next().map_or(0, char::len_utf8);
            continue;
        }
        let Some(mut mark) = mark_at(within, at, c, is_code) else {
            at += c.len_utf8();
            continue;
        };
        if is_code && endless.contains(&(c, mark.count)) {
            mark.count = 1;
        }
        let start = at + c.len_utf8() * mark.count;
        let end = if c == '\'' && has_lone && mark.count == 1 {
            end_of_letter(within, start)
        } else if endless.contains(&(c, mark.count)) {
            None
        } else {
            let mut end = is_strict.then(|| end_of(within, start, &mark, true)).flatten();
            if end.is_none() {
                end = end_of(within, start, &mark, false);
                is_strict &= end.is_none();
            }
            if end.is_none() {
                endless.push((c, mark.count));
                if is_code && mark.count > 1 {
                    continue;
                }
            }
            end
        };
        let Some(end) = end else {
            at = start;
            continue;
        };
        let pair = Pair { outer: at..end + mark.close.len_utf8() * mark.count, inner: start..end };
        if pair.inner.start <= selected.start && selected.end <= pair.inner.end {
            return Some(pair);
        }
        at = pair.outer.end;
    }
    None
}

/// The mark that opens at a place, where `c` is.
fn mark_at(text: &str, at: usize, c: char, is_code: bool) -> Option<Mark> {
    let before = text[..at].chars().next_back();
    let close = match c {
        '`' => '`',
        '“' => '”',
        '‘' => '’',
        '"' if is_code => '"',
        // Not an apostrophe, nor inches, nor the end of what someone said.
        '"' | '\'' if before.is_none_or(|c| !c.is_alphanumeric() && !".,!?".contains(c)) => c,
        '\'' if is_code && !before.is_some_and(char::is_alphanumeric) => c,
        '"' | '\'' if has_prefix(&text[..at]) => c,
        _ => return None,
    };
    let most = if is_code { 3 } else { usize::MAX };
    let run = || text[at..].chars().take(most).take_while(|other| *other == c).count();
    let count = match c {
        '`' if !is_code => run(),
        '"' | '\'' | '`' if is_code && run() == 3 => 3,
        _ => 1,
    };
    Some(Mark { close, count })
}

fn has_prefix(before: &str) -> bool {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    // No more letters than a prefix can have, and one before them.
    let start = before.char_indices().rev().take(3).take_while(|(_, c)| is_part(*c)).last().map(|(at, _)| at);
    start.is_some_and(|start| PREFIXES.contains(&before[start..].to_ascii_lowercase().as_str()))
}

/// Where a mark ends that was opened before `start`. With `is_strict`, one after a backslash and two in a row are part
/// of the text.
fn end_of(text: &str, start: usize, mark: &Mark, is_strict: bool) -> Option<usize> {
    let mut at = start;
    while let Some(c) = text[at..].chars().next() {
        let after = at + c.len_utf8();
        if c == '\\' && is_strict {
            at = after + text[after..].chars().next().map_or(0, char::len_utf8);
            continue;
        }
        if c != mark.close {
            at = after;
            continue;
        }
        let run = text[at..].chars().take_while(|other| *other == c).take(mark.count + 1).count();
        let next = text[at + c.len_utf8() * run..].chars().next();
        let is_apostrophe = matches!(c, '\'' | '’') && next.is_some_and(char::is_alphanumeric);
        let is_double = is_strict && mark.count == 1 && run == 2;
        if run >= mark.count && !is_double && !is_apostrophe {
            return Some(at);
        }
        at += c.len_utf8() * run;
    }
    None
}

/// Where the quote after a single letter is.
fn end_of_letter(text: &str, start: usize) -> Option<usize> {
    let mut letters = text[start..].char_indices();
    let (_, first) = letters.next()?;
    if first != '\\' {
        return letters.next().filter(|(_, c)| *c == '\'').map(|(at, _)| start + at);
    }
    // Such as `'\u{1F600}'`. What comes right after the backslash can be a quote itself.
    letters.skip(1).take(10).find(|(_, c)| *c == '\'').map(|(at, _)| start + at)
}
