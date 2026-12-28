//! Turning lines of code into comments, and back.
use crate::languages::Language;

/// What makes a comment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marks {
    /// Before the text of each line.
    Line(&'static str),
    /// Around all of the lines.
    Around(&'static str, &'static str),
}

/// A change to the text: `insert` takes the place of `remove` bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub at: usize,
    pub remove: usize,
    pub insert: String,
}

const SLASHES: Marks = Marks::Line("//");
const HASH: Marks = Marks::Line("#");

/// The marks of a language, in a file with this ending, where the text has this style.
pub fn marks(language: &Language, end: &str, style: u8) -> Option<Marks> {
    Some(match language.lexer {
        // JavaScript and PHP in a page.
        "hypertext" if matches!(style, 40..=53 | 104 | 118..=127) => SLASHES,
        "hypertext" | "xml" => Marks::Around("<!--", "-->"),
        // Those that came later than CSS.
        "css" if !language.options.is_empty() => SLASHES,
        "css" => Marks::Around("/*", "*/"),
        "cpp" | "dart" | "json" | "pascal" | "rust" | "zig" => SLASHES,
        "haskell" | "lua" | "sql" => Marks::Line("--"),
        "batch" => Marks::Line("rem"),
        "latex" => Marks::Line("%"),
        "vb" => Marks::Line("'"),
        // Windows only knows this one.
        "props" if matches!(end, "ini" | "inf" | "reg") => Marks::Line(";"),
        "diff" => return None,
        _ => HASH,
    })
}

/// What makes comments of whole lines, or turns them back if all of them are. The changes go from the first to the
/// last. `None` if that isn't possible, because there is a comment inside already.
pub fn toggle(text: &str, marks: Marks) -> Option<Vec<Edit>> {
    match marks {
        Marks::Line(mark) => Some(toggle_lines(text, mark)),
        Marks::Around(open, close) => toggle_around(text, open, close),
    }
}

fn toggle_lines(text: &str, mark: &str) -> Vec<Edit> {
    let mut lines = Vec::new();
    let mut start = 0;
    // Between the two that end a line there is an empty one, which is left out.
    for line in text.split(['\r', '\n']) {
        if !line.trim().is_empty() {
            let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
            lines.push((start, indent, &line[indent.len()..]));
        }
        start += line.len() + 1;
    }
    let Some((_, first, _)) = lines.first() else {
        return vec![Edit { at: end_of_first(text), remove: 0, insert: format!("{mark} ") }];
    };
    let length = |body: &str| marked(body, mark);
    if lines.iter().all(|(_, _, body)| length(body).is_some()) {
        let remove = |(start, indent, body): &(usize, &str, &str)| Edit {
            at: start + indent.len(),
            remove: length(body).unwrap_or(0),
            insert: String::new(),
        };
        return lines.iter().map(remove).collect();
    }
    // The marks go below each other, where all lines still have the same indentation.
    let same = |one: &str, two: &str| one.bytes().zip(two.bytes()).take_while(|(one, two)| one == two).count();
    let column = lines.iter().map(|(_, indent, _)| same(first, indent)).min().unwrap_or(0);
    lines.iter().map(|(start, _, _)| Edit { at: start + column, remove: 0, insert: format!("{mark} ") }).collect()
}

/// How long the mark at the start of a line is, with the space after it.
fn marked(body: &str, mark: &str) -> Option<usize> {
    let is_there = body.get(..mark.len()).is_some_and(|start| start.eq_ignore_ascii_case(mark));
    let rest = body.get(mark.len()..)?;
    let is_word = mark.ends_with(|c: char| c.is_alphanumeric()) && rest.starts_with(|c: char| c.is_alphanumeric());
    (is_there && !is_word).then_some(mark.len() + rest.starts_with(' ') as usize)
}

fn toggle_around(text: &str, open: &str, close: &str) -> Option<Vec<Edit>> {
    let body = text.trim();
    if body.is_empty() {
        return Some(vec![Edit { at: end_of_first(text), remove: 0, insert: format!("{open}  {close}") }]);
    }
    let start = text.len() - text.trim_start().len();
    let end = start + body.len();
    let inside = body.strip_prefix(open).and_then(|rest| rest.strip_suffix(close));
    if inside.unwrap_or(body).contains(open) || inside.unwrap_or(body).contains(close) {
        return None;
    }
    let edit = |at, remove, insert| Edit { at, remove, insert };
    let Some(inside) = inside else {
        return Some(vec![edit(start, 0, format!("{open} ")), edit(end, 0, format!(" {close}"))]);
    };
    let before = inside.starts_with(' ') as usize;
    let after = (inside.len() > before && inside.ends_with(' ')) as usize;
    let last = close.len() + after;
    Some(vec![edit(start, open.len() + before, String::new()), edit(end - last, last, String::new())])
}

/// Whether the text of a page ends in its styles, which have other marks than the page.
pub fn is_in_style(before: &str) -> bool {
    for (at, _) in before.rmatch_indices('<') {
        let tag = &before.as_bytes()[at + 1..];
        let is = |name: &[u8]| {
            let is_end = |byte: &u8| !byte.is_ascii_alphanumeric() && *byte != b'-';
            tag.get(..name.len()).is_some_and(|start| start.eq_ignore_ascii_case(name))
                && tag.get(name.len()).is_some_and(is_end)
        };
        if is(b"/style") {
            return false;
        }
        if is(b"style") {
            return tag.contains(&b'>');
        }
    }
    false
}

/// Where the first line ends.
fn end_of_first(text: &str) -> usize {
    text.find(['\r', '\n']).unwrap_or(text.len())
}
