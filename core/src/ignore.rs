//! What the files named `.gitignore` leave out.
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The rules that count in a folder: its own, and those of the folders above it.
#[derive(Clone, Default)]
pub struct Ignored(Option<Arc<Layer>>);

struct Layer {
    folder: PathBuf,
    rules: Vec<Rule>,
    above: Ignored,
    /// How many bytes the rules have together with those above, and how many folders these are from.
    len: usize,
    depth: usize,
}

/// More than this in a folder and those above it isn't read. The largest ones that people use have a few kilobytes, but
/// a folder from somebody else could have so many that they fill the memory.
pub const MOST: usize = 64 << 10;
const DEEPEST: usize = 100;

struct Rule {
    parts: Vec<Part>,
    is_for_folders: bool,
    /// It takes back what a rule before it said.
    is_back: bool,
}

/// A part of a rule, between two slashes.
enum Part {
    /// Any number of folders, also none.
    Folders,
    Name(Vec<Sign>),
}

enum Sign {
    /// Any letters, also none.
    Any,
    One,
    Letter(char),
    /// One of these letters, or with `is_not` one that isn't among them.
    Among { ranges: Vec<(char, char)>, is_not: bool },
}

impl Ignored {
    /// The rules for a folder with a `.gitignore` that has this text, where these ones count already.
    pub fn with(&self, folder: &Path, text: &str) -> Ignored {
        let (len, depth) = self.0.as_ref().map_or((0, 0), |layer| (layer.len, layer.depth));
        let (len, depth) = (len + text.len(), depth + 1);
        if len > MOST || depth > DEEPEST {
            return self.clone();
        }
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let rules: Vec<_> = text.lines().filter_map(rule).collect();
        if rules.is_empty() {
            return self.clone();
        }
        Ignored(Some(Arc::new(Layer { folder: folder.into(), rules, above: self.clone(), len, depth })))
    }

    /// Whether it leaves out a file or folder. It doesn't look at the folders above that, which can be left out too.
    pub fn has(&self, path: &Path, is_folder: bool) -> bool {
        let mut next = &self.0;
        while let Some(layer) = next {
            let names = path.strip_prefix(&layer.folder).unwrap_or(Path::new(""));
            let names: Vec<Vec<char>> =
                names.iter().map(|name| name.to_string_lossy().chars().map(small).collect()).collect();
            let fits = |rule: &&Rule| (is_folder || !rule.is_for_folders) && fits_path(&rule.parts, &names);
            if let Some(rule) = layer.rules.iter().rev().find(fits) {
                return !rule.is_back;
            }
            next = &layer.above.0;
        }
        false
    }
}

/// Windows doesn't tell small letters from large ones, and so git doesn't either there.
fn small(letter: char) -> char {
    if letter.is_ascii() { letter.to_ascii_lowercase() } else { letter.to_lowercase().next().unwrap_or(letter) }
}

fn rule(line: &str) -> Option<Rule> {
    let mut text = line;
    // Spaces at the end don't count, except after a backslash.
    while let Some(rest) = text.strip_suffix(' ').filter(|rest| !rest.ends_with('\\')) {
        text = rest;
    }
    if text.starts_with('#') {
        return None;
    }
    let (is_back, text) = text.strip_prefix('!').map_or((false, text), |rest| (true, rest));
    let (is_for_folders, text) = text.strip_suffix('/').map_or((false, text), |rest| (true, rest));
    let names = text.strip_prefix('/').unwrap_or(text);
    if names.is_empty() {
        return None;
    }
    // Without a slash, it can be at any depth.
    let mut parts = if text.contains('/') { Vec::new() } else { vec![Part::Folders] };
    let is_deep = text.contains('/');
    for name in names.split('/') {
        parts.push(if is_deep && name == "**" { Part::Folders } else { Part::Name(signs(name)?) });
    }
    if let Some(Part::Folders) = parts.last() {
        // This is for what is in the folder, but not for the folder.
        parts.push(Part::Name(vec![Sign::Any]));
    }
    Some(Rule { parts, is_for_folders, is_back })
}

/// `None` if it can't fit anything.
fn signs(name: &str) -> Option<Vec<Sign>> {
    let mut signs = Vec::new();
    let mut letters = name.chars();
    while let Some(letter) = letters.next() {
        signs.push(match letter {
            '*' => Sign::Any,
            '?' => Sign::One,
            '\\' => Sign::Letter(small(letters.next()?)),
            '[' => {
                let rest = letters.as_str();
                let is_not = rest.starts_with(['!', '^']);
                if is_not {
                    letters.next();
                }
                let (mut ranges, mut is_first) = (Vec::new(), true);
                loop {
                    let from = match letters.next()? {
                        ']' if !is_first => break,
                        '[' if letters.as_str().starts_with(':') => {
                            let (name, rest) = letters.as_str()[1..].split_once(":]")?;
                            ranges.extend(class(name)?);
                            (letters, is_first) = (rest.chars(), false);
                            continue;
                        }
                        '\\' => letters.next()?,
                        letter => letter,
                    };
                    is_first = false;
                    let mut ahead = letters.clone();
                    let to = match (ahead.next(), ahead.next()) {
                        (Some('-'), Some(to)) if to != ']' => {
                            letters = ahead;
                            if to == '\\' { letters.next()? } else { to }
                        }
                        _ => from,
                    };
                    ranges.push((from, to));
                }
                Sign::Among { ranges, is_not }
            }
            letter => Sign::Letter(small(letter)),
        });
    }
    Some(signs)
}

/// The letters of a class such as `[:digit:]`.
fn class(name: &str) -> Option<&'static [(char, char)]> {
    Some(match name {
        "alnum" => &[('0', '9'), ('A', 'Z'), ('a', 'z')],
        "alpha" => &[('A', 'Z'), ('a', 'z')],
        "blank" => &[(' ', ' '), ('\t', '\t')],
        "cntrl" => &[('\0', '\x1F'), ('\x7F', '\x7F')],
        "digit" => &[('0', '9')],
        "graph" => &[('!', '~')],
        "lower" => &[('a', 'z')],
        "print" => &[(' ', '~')],
        "punct" => &[('!', '/'), (':', '@'), ('[', '`'), ('{', '~')],
        "space" => &[(' ', ' '), ('\t', '\r')],
        "upper" => &[('A', 'Z')],
        "xdigit" => &[('0', '9'), ('A', 'F'), ('a', 'f')],
        _ => return None,
    })
}

fn fits_path(parts: &[Part], names: &[Vec<char>]) -> bool {
    let is_any = |part: &Part| matches!(part, Part::Folders);
    fits(parts, names, is_any, |part, name| match part {
        Part::Name(signs) => fits(signs, name, |sign| matches!(sign, Sign::Any), fits_letter),
        Part::Folders => false,
    })
}

fn fits_letter(sign: &Sign, letter: &char) -> bool {
    match sign {
        Sign::Letter(wanted) => wanted == letter,
        Sign::Among { ranges, is_not } => {
            let has = |letter: char| ranges.iter().any(|(from, to)| (*from..=*to).contains(&letter));
            (has(*letter) || letter.to_uppercase().next().is_some_and(has)) != *is_not
        }
        Sign::One => true,
        Sign::Any => false,
    }
}

/// Whether all things fit the signs in their order, where some signs are for any number of things.
fn fits<S, T>(signs: &[S], things: &[T], is_any: impl Fn(&S) -> bool, is_one: impl Fn(&S, &T) -> bool) -> bool {
    let (mut sign, mut thing) = (0, 0);
    // Where to go on if it doesn't fit. Only the last such sign matters, so this can't take long.
    let mut back = None;
    while thing < things.len() {
        match signs.get(sign) {
            Some(any) if is_any(any) => {
                sign += 1;
                back = Some((sign, thing));
            }
            Some(one) if is_one(one, &things[thing]) => (sign, thing) = (sign + 1, thing + 1),
            _ => {
                let Some((after, from)) = back else { return false };
                back = Some((after, from + 1));
                (sign, thing) = (after, from + 1);
            }
        }
    }
    signs[sign..].iter().all(is_any)
}
