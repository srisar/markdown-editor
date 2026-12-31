//! What the light bulb beside the text says about a place.
use std::ops::Range;

/// Longer texts are cut off in a menu, in characters.
const LONGEST: usize = 60;
/// How web addresses start.
const WEB: [&str; 2] = ["https://", "http://"];

/// A number with commas, such as 12,345.
fn number(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn count(value: usize, name: &str) -> String {
    format!("{} {name}{}", number(value), if value == 1 { "" } else { "s" })
}

/// A text that isn't too long for a menu.
pub fn short(text: &str) -> String {
    match text.char_indices().nth(LONGEST) {
        None => text.to_string(),
        Some(_) => text.chars().take(LONGEST - 1).chain(['…']).collect(),
    }
}

/// How much is selected.
pub fn about(text: &str, characters: usize) -> String {
    let lines = text.lines().count();
    let start = if lines > 1 { count(lines, "line") + ", " } else { String::new() };
    format!("{start}{}, {}", count(text.split_whitespace().count(), "word"), count(characters, "character"))
}

/// How many times a word is in the file. Nobody counts more than `most`.
pub fn about_word(word: &str, places: usize, most: usize) -> String {
    let word = short(word);
    match places {
        ..=1 => format!("{word}: only here in this file"),
        _ if places > most => format!("{word}: more than {} places in this file", number(most)),
        _ => format!("{word}: {} places in this file", number(places)),
    }
}

/// The web address in a line with all that is selected, or with the caret.
pub fn address_at(line: &str, selected: Range<usize>) -> Option<Range<usize>> {
    let ends = |c: char| c.is_whitespace() || c.is_control() || "\"'`<>|\\^{}“”‘’".contains(c);
    let before = &line[..selected.start];
    let start = before.char_indices().rev().find(|(_, c)| ends(*c)).map_or(0, |(at, c)| at + c.len_utf8());
    let end = line[start..].find(ends).map_or(line.len(), |end| start + end);
    let part = &line[start..end];
    // There can be a bracket before it, or another address.
    let is_start = |at: &usize| {
        let rest = &part.as_bytes()[*at..];
        let is_web = |web: &str| rest.len() > web.len() && rest[..web.len()].eq_ignore_ascii_case(web.as_bytes());
        WEB.into_iter().any(is_web) && !part[..*at].ends_with(char::is_alphanumeric)
    };
    let offset = part.char_indices().map(|(at, _)| at).filter(is_start).last()?;
    let mut address = &part[offset..];
    // What ends the sentence isn't part of it, nor a bracket that was opened before it.
    while let Some(last) = address.chars().next_back() {
        let is_open = last == ')' && address.matches('(').count() < address.matches(')').count();
        if !is_open && !".,;:!?]*".contains(last) {
            break;
        }
        address = &address[..address.len() - last.len_utf8()];
    }
    let found = start + offset..start + offset + address.len();
    let has_more = !WEB.iter().any(|web| address.len() <= web.len() && web.starts_with(address));
    (has_more && found.start <= selected.start && selected.end <= found.end).then_some(found)
}

/// Where the selected text is, or the caret. If there are more lines, it is the one with the caret.
pub struct Spot {
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
}

/// The left and top of a bulb with this `side`, at a corner of the text and where no other text is, as `is_free` says.
/// The upper right corner is the first choice, also if there is text everywhere.
pub fn corner(
    spot: &Spot, side: i32, across: Range<i32>, height: i32, is_free: impl Fn(i32, i32) -> bool,
) -> (i32, i32) {
    let (above, before) = (spot.top - side, spot.left - side);
    let beside = spot.top + (spot.bottom - spot.top - side) / 2;
    let places = [
        (spot.right, above), (before, above), (spot.right, beside), (spot.right, spot.bottom), (before, spot.bottom),
    ];
    let fits = |(x, y): &(i32, i32)| *x >= across.start && x + side <= across.end && *y >= 0 && y + side <= height;
    let found = places.iter().find(|place| fits(place) && is_free(place.0, place.1));
    found.copied().unwrap_or_else(|| {
        let left = spot.right.min(across.end - side).max(across.start);
        (left, if above >= 0 { above } else { spot.bottom })
    })
}
