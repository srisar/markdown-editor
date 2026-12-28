//! Changing whole lines of any text. Every line end stays as it is, also where they are mixed.

/// The texts of the lines, and what ends each of them.
struct Lines<'a> {
    texts: Vec<&'a str>,
    ends: Vec<&'a str>,
    /// What ends the last line of all, which is an empty one below this that isn't counted.
    last: &'a str,
}

impl<'a> Lines<'a> {
    fn read(text: &'a str) -> Lines<'a> {
        let (mut texts, mut ends, mut rest) = (Vec::new(), Vec::new(), text);
        while let Some(at) = rest.find(['\n', '\r']) {
            let len = if rest[at..].starts_with("\r\n") { 2 } else { 1 };
            texts.push(&rest[..at]);
            ends.push(&rest[at..at + len]);
            rest = &rest[at + len..];
        }
        let last = if rest.is_empty() { ends.pop().unwrap_or("") } else { "" };
        if !rest.is_empty() || texts.is_empty() {
            texts.push(rest);
        }
        Lines { texts, ends, last }
    }

    fn write(&self) -> String {
        let mut out = String::new();
        for (index, text) in self.texts.iter().enumerate() {
            if index > 0 {
                out += self.ends[index - 1];
            }
            out += text;
        }
        // Without any lines, there is nothing to end either.
        if self.texts.is_empty() { out } else { out + self.last }
    }
}

pub fn sort(text: &str, backwards: bool) -> String {
    let mut lines = Lines::read(text);
    lines.texts.sort_by_cached_key(|line| (line.to_lowercase(), line.to_string()));
    if backwards {
        lines.texts.reverse();
    }
    lines.write()
}

/// Leaves out lines that were there before.
pub fn unique(text: &str) -> String {
    let mut lines = Lines::read(text);
    let mut seen = std::collections::HashSet::new();
    lines.texts.retain(|line| line.trim().is_empty() || seen.insert(*line));
    lines.write()
}

pub fn without_empty(text: &str) -> String {
    let mut lines = Lines::read(text);
    lines.texts.retain(|line| !line.trim().is_empty());
    lines.write()
}

/// Takes the spaces and tabs at the end of lines away. In markdown, the two that make a line break stay.
/// `next` is the line after the text.
pub fn trim_ends(text: &str, next: &str, is_markdown: bool) -> String {
    let mut lines = Lines::read(text);
    let texts = lines.texts.clone();
    for (index, line) in lines.texts.iter_mut().enumerate() {
        let trimmed = line.trim_end_matches([' ', '\t']);
        let goes_on = !texts.get(index + 1).unwrap_or(&next).trim().is_empty();
        let is_break = is_markdown && goes_on && !trimmed.is_empty() && line[trimmed.len()..].starts_with("  ");
        *line = if is_break { &line[..trimmed.len() + 2] } else { trimmed };
    }
    lines.write()
}

/// Reads a line, and a column after a colon or a comma. Both count from 1.
pub fn place(text: &str) -> Option<(usize, usize)> {
    let (line, column) = text.split_once([':', ',']).unwrap_or((text, ""));
    let number = |text: &str| text.trim().parse().ok().filter(|number| *number > 0);
    let column = if column.trim().is_empty() { 1 } else { number(column)? };
    Some((number(line)?, column))
}
