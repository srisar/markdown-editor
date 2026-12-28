//! Indentation of code: what a file uses, and what Enter writes.

/// How the lines of a file are indented.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Indent {
    pub tabs: bool,
    /// Spaces per level, if that can be told.
    pub width: Option<usize>,
}

/// How many lines to look at.
const ENOUGH: usize = 5000;
const WIDEST: usize = 8;

/// Finds out how a file is indented. `None` if none of its lines are.
pub fn of(text: &str) -> Option<Indent> {
    let (mut tabs, mut spaces, mut before) = (0, 0, 0);
    let mut steps = [0; WIDEST + 1];
    for line in text.split(['\r', '\n']).filter(|line| !line.is_empty()).take(ENOUGH) {
        let body = line.trim_start_matches([' ', '\t']);
        // The stars of a long comment are one off.
        if body.is_empty() || body.starts_with('*') {
            continue;
        }
        let indent = &line[..line.len() - body.len()];
        if indent.starts_with('\t') {
            tabs += 1;
            continue;
        }
        spaces += !indent.is_empty() as usize;
        let step = indent.len().abs_diff(before);
        if (2..=WIDEST).contains(&step) {
            steps[step] += 1;
        }
        before = indent.len();
    }
    if tabs == 0 && spaces == 0 {
        return None;
    }
    if tabs >= spaces {
        return Some(Indent { tabs: true, width: None });
    }
    let most = steps.iter().max().copied().unwrap_or(0);
    let width = steps.iter().position(|count| *count == most && most > 0);
    Some(Indent { tabs: false, width })
}

/// What Enter writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Enter {
    pub text: String,
    /// Where the caret goes in it.
    pub caret: usize,
    /// How many bytes after the caret it takes the place of.
    pub skip: usize,
}

/// Starts a new line below `before`, which is the line up to the caret. It is one `unit` deeper after an opening
/// bracket, or after a colon in languages where that starts a block, but not if that is in text or a comment.
pub fn enter(before: &str, after: &str, eol: &str, unit: &str, colon: bool, is_code: bool) -> Enter {
    let indent = &before[..before.len() - before.trim_start_matches([' ', '\t']).len()];
    let last = before.trim_end().chars().next_back().filter(|_| is_code);
    let close = match last {
        Some('{') => Some('}'),
        Some('[') => Some(']'),
        Some('(') => Some(')'),
        _ => None,
    };
    if close.is_none() && !(colon && last == Some(':')) {
        let text = format!("{eol}{indent}");
        return Enter { caret: text.len(), text, skip: 0 };
    }
    let deeper = format!("{eol}{indent}{unit}");
    let rest = after.trim_start_matches([' ', '\t']);
    if close.is_some_and(|close| rest.starts_with(close)) {
        let text = format!("{deeper}{eol}{indent}");
        return Enter { caret: deeper.len(), text, skip: after.len() - rest.len() };
    }
    Enter { caret: deeper.len(), text: deeper, skip: 0 }
}
