//! Closing brackets, quotes and markdown marks while typing.

/// What is closed automatically.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct On {
    /// `()`, `[]`, `{}` and quotes.
    pub brackets: bool,
    /// Whether `'` is one of the quotes. In some languages it often stands alone.
    pub apostrophes: bool,
    /// `*`, `_`, `~` and backticks.
    pub marks: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Typed {
    /// Nothing special: insert the character.
    Plain,
    /// The character is already there: move past it.
    Skip,
    /// Insert the character, and this after the caret.
    Pair(String),
    /// Put these around the selection.
    Surround(char, char),
}

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Open(char),
    Close(char),
    Quote,
    Mark,
}

fn class(c: char, on: On) -> Option<Class> {
    Some(match c {
        '(' if on.brackets => Class::Open(')'),
        '[' if on.brackets => Class::Open(']'),
        '{' if on.brackets => Class::Open('}'),
        ')' if on.brackets => Class::Close('('),
        ']' if on.brackets => Class::Close('['),
        '}' if on.brackets => Class::Close('{'),
        '"' if on.brackets => Class::Quote,
        '\'' if on.brackets && on.apostrophes => Class::Quote,
        '*' | '_' | '~' | '`' if on.marks => Class::Mark,
        _ => return None,
    })
}

/// What typing `c` should do, given the line before and after the selection.
pub fn typed(c: char, before: &str, selected: &str, after: &str, on: On) -> Typed {
    let Some(class) = class(c, on) else { return Typed::Plain };
    if !selected.is_empty() {
        return match class {
            Class::Open(close) => Typed::Surround(c, close),
            Class::Quote => Typed::Surround(c, c),
            Class::Mark if !selected.contains(['\r', '\n']) => Typed::Surround(c, c),
            _ => Typed::Plain,
        };
    }
    let (previous, next) = (before.chars().next_back(), after.chars().next());
    if previous == Some('\\') {
        return Typed::Plain;
    }
    let has_room = next.is_none_or(|next| next != c && !next.is_alphanumeric() && !"([{\\".contains(next));
    match class {
        Class::Open(close) if has_room => Typed::Pair(close.into()),
        Class::Close(open) if next == Some(c) => {
            let count = |c: char| before.matches(c).count() + after.matches(c).count();
            if count(open) > count(c) { Typed::Plain } else { Typed::Skip }
        }
        Class::Quote | Class::Mark if next == Some(c) => {
            if class == Class::Mark && c != '`' && is_empty_pair(c, before, after) {
                return Typed::Pair(c.into());
            }
            let ends_here = previous.is_some_and(|previous| !previous.is_whitespace());
            if ends_here || before.matches(c).count() % 2 == 1 { Typed::Skip } else { Typed::Plain }
        }
        Class::Quote if has_room && may_open(before) => Typed::Pair(c.into()),
        // At the start of a line, `*` may be a bullet. Only a second one shows that it isn't.
        Class::Mark if c == '*' && at_line_start(before) => Typed::Plain,
        Class::Mark if c == '*' && has_room && before.strip_suffix('*').is_some_and(at_line_start) => {
            Typed::Pair("**".into())
        }
        Class::Mark if has_room && previous != Some(c) && may_open(before) => Typed::Pair(c.into()),
        _ => Typed::Plain,
    }
}

/// Whether Backspace should also remove the character after the caret.
pub fn erases_pair(before: &str, after: &str, on: On) -> bool {
    let (Some(previous), Some(next)) = (before.chars().next_back(), after.chars().next()) else { return false };
    match class(previous, on) {
        Some(Class::Open(close)) => next == close,
        Some(Class::Quote | Class::Mark) => next == previous && is_empty_pair(previous, before, after),
        _ => false,
    }
}

/// Whether the caret is between as many opening as closing `c`s, with nothing in between.
fn is_empty_pair(c: char, before: &str, after: &str) -> bool {
    let (outside, rest) = (before.trim_end_matches(c), after.trim_start_matches(c));
    before.len() - outside.len() == after.len() - rest.len()
        && may_open(outside)
        && !rest.starts_with(char::is_alphanumeric)
}

/// Whether a quote or mark after `before` would begin something, rather than end it.
fn may_open(before: &str) -> bool {
    before.chars().next_back().is_none_or(|c| c.is_whitespace() || "([{\"'*_~".contains(c))
}

/// Whether only spaces and quote marks come first.
fn at_line_start(before: &str) -> bool {
    before.chars().all(|c| c.is_whitespace() || c == '>')
}
