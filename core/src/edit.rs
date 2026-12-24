//! Editing commands, expressed as text in, replacement out.
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub enum Enter {
    /// Nothing special: insert a plain line break.
    Plain,
    /// Insert a line break followed by this list or quote prefix.
    Continue(String),
    /// The item is empty: remove this many bytes from the line start instead.
    EndList(usize),
}

/// What Enter should do, given the line up to the caret and the rest of it.
pub fn enter(before: &str, after: &str) -> Enter {
    let bytes = before.as_bytes();
    let spaces = |from: usize| bytes[from..].iter().take_while(|&&b| b == b' ' || b == b'\t').count();
    let mut at = spaces(0);
    let mut quoted = false;
    while bytes.get(at) == Some(&b'>') {
        quoted = true;
        at += 1;
        at += spaces(at);
    }
    let lead = &before[..at];
    let (next, len) = match list_marker(&before[at..]) {
        Some((next, len)) => (format!("{lead}{next}"), at + len),
        None if quoted => (lead.to_string(), at),
        None => return Enter::Plain,
    };
    if before[len..].trim().is_empty() && after.trim().is_empty() {
        Enter::EndList(len)
    } else {
        Enter::Continue(next)
    }
}

/// Reads a marker such as `- `, `3. ` or `- [x] `. Returns the one that should follow it, and its length.
fn list_marker(line: &str) -> Option<(String, usize)> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let (next, len) = match line.as_bytes().get(digits)? {
        b'-' | b'*' | b'+' if digits == 0 => (line[..1].to_string(), 1),
        b'.' | b')' if (1..=9).contains(&digits) => {
            let number: u64 = line[..digits].parse().ok()?;
            (format!("{}{}", number + 1, &line[digits..=digits]), digits + 1)
        }
        _ => return None,
    };
    let rest = &line[len..];
    let gap = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    if gap == 0 {
        return None;
    }
    let mut next = next + &rest[..gap];
    let mut len = len + gap;
    if ["[ ] ", "[x] ", "[X] "].iter().any(|task| line[len..].starts_with(task)) {
        next.push_str("[ ] ");
        len += 4;
    }
    Some((next, len))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub range: Range<usize>,
    pub text: String,
    /// The selection afterwards.
    pub select: Range<usize>,
}

/// Adds `mark` (such as `**`) around the selection, or removes it if already there.
/// With no selection it uses the word at the caret.
pub fn toggle_mark(text: &str, sel: Range<usize>, mark: &str) -> Change {
    let sel = if sel.is_empty() { word_at(text, sel.start) } else { sel };
    let c = mark.chars().next().unwrap_or('*');
    let len = mark.len();
    let count = |s: &str, from_end: bool| {
        if from_end { s.chars().rev().take_while(|&x| x == c).count() } else { s.chars().take_while(|&x| x == c).count() }
    };
    // `*` and `**` share a character, so tell them apart by how many there are.
    let has = |n: usize| if mark == "*" { n % 2 == 1 } else { n >= len };
    let inner = &text[sel.clone()];

    if has(count(&text[..sel.start], true)) && has(count(&text[sel.end..], false)) {
        let start = sel.start - len;
        return Change {
            range: start..sel.end + len,
            text: inner.to_string(),
            select: start..start + inner.len(),
        };
    }
    if inner.len() > 2 * len && has(count(inner, false)) && has(count(inner, true)) {
        let bare = &inner[len..inner.len() - len];
        return Change {
            range: sel.clone(),
            text: bare.to_string(),
            select: sel.start..sel.start + bare.len(),
        };
    }
    let start = sel.start + len;
    Change {
        range: sel.clone(),
        text: format!("{mark}{inner}{mark}"),
        select: start..start + inner.len(),
    }
}

fn word_at(text: &str, at: usize) -> Range<usize> {
    let before = &text[..at];
    let after = &text[at..];
    let start = before.trim_end_matches(char::is_alphanumeric).len();
    let end = at + after.len() - after.trim_start_matches(char::is_alphanumeric).len();
    start..end
}

/// Makes a line a heading of `level`, or plain text if it already is one (or level is 0).
pub fn set_heading(line: &str, level: usize) -> String {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    let is_heading = (1..=6).contains(&hashes) && line[hashes..].starts_with(' ');
    let (current, title) = if is_heading { (hashes, line[hashes..].trim_start()) } else { (0, line) };
    if level == 0 || level == current {
        title.to_string()
    } else {
        format!("{} {title}", "#".repeat(level))
    }
}

/// Adds `prefix` (such as `- `) to every non-blank line, or removes it if all have it.
pub fn toggle_prefix(lines: &str, prefix: &str) -> String {
    let blank = |line: &str| line.trim().is_empty();
    if lines.split('\n').all(blank) {
        return format!("{prefix}{lines}");
    }
    let remove = lines.split('\n').all(|line| blank(line) || line.starts_with(prefix));
    let mut out = String::with_capacity(lines.len());
    for line in lines.split_inclusive('\n') {
        if remove {
            out.push_str(line.strip_prefix(prefix).unwrap_or(line));
        } else {
            if !blank(line) && !line.starts_with(prefix) {
                out.push_str(prefix);
            }
            out.push_str(line);
        }
    }
    out
}
