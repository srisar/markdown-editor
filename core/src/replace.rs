//! Replaces what the search in all files found, and takes that back.
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

/// A text with these places replaced, which are in their order.
pub fn apply(text: &str, edits: &[(Range<usize>, impl AsRef<str>)]) -> String {
    let mut done = String::with_capacity(text.len());
    let mut from = 0;
    for (place, with) in edits {
        done += &text[from..place.start];
        done += with.as_ref();
        from = place.end;
    }
    done + &text[from..]
}

/// What a text is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// As it was before something was replaced.
    Before,
    /// As it was right after that.
    After,
    /// Somebody changed it since then.
    Other,
}

/// What is needed to take back what was replaced in a text.
pub struct Undo {
    /// Where it was, in the text as it is now, and what.
    replaced: Vec<(usize, String)>,
    /// How long the new text is that is in all these places.
    len: usize,
    before: u64,
    after: u64,
}

fn hash(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

impl Undo {
    /// Replaces something in a text. `places` are in their order.
    pub fn new(text: &str, places: &[Range<usize>], with: &str) -> (String, Undo) {
        let edits: Vec<_> = places.iter().map(|place| (place.clone(), with)).collect();
        let now = apply(text, &edits);
        // Where the next one is by now.
        let mut taken = 0;
        let replaced = places.iter().enumerate().map(|(index, place)| {
            let at = place.start - taken + index * with.len();
            taken += place.len();
            (at, text[place.clone()].to_string())
        });
        let undo = Undo { replaced: replaced.collect(), len: with.len(), before: hash(text), after: hash(&now) };
        (now, undo)
    }

    pub fn count(&self) -> usize {
        self.replaced.len()
    }

    /// What takes it back in the text that `new` gave.
    pub fn edits(&self) -> Vec<(Range<usize>, &str)> {
        self.replaced.iter().map(|(at, before)| (*at..at + self.len, before.as_str())).collect()
    }

    pub fn state(&self, text: &str) -> State {
        match hash(text) {
            now if now == self.after => State::After,
            now if now == self.before => State::Before,
            _ => State::Other,
        }
    }
}
