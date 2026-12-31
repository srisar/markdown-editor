//! Suggestions for the word that is being written: the words that are in the text already, and those of the language.
use std::collections::HashMap;

/// More than this isn't looked through by anybody.
const MOST: usize = 100;
/// Longer ones aren't words but data, in bytes.
const LONGEST: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub word: String,
    /// Whether the language brings it, and it isn't only from the text.
    pub is_language: bool,
}

/// What the letters of a word can be. In some languages, a dash can be within one, as in `font-size`.
#[derive(Clone, Copy)]
pub struct Letters {
    pub dash: bool,
}

impl Letters {
    fn is_letter(self, c: char) -> bool {
        c == '_' || c.is_alphanumeric() || (self.dash && c == '-')
    }

    /// The part of a word that is right before the caret. It is empty if there is none, and `None` in a number.
    pub fn typed(self, before: &str) -> Option<&str> {
        let start = before.char_indices().rev().take_while(|(_, c)| self.is_letter(*c)).last();
        let word = before[start.map_or(before.len(), |(at, _)| at)..].trim_start_matches('-');
        (!word.starts_with(char::is_numeric)).then_some(word)
    }

    /// Whether the text goes on with a letter of the same word.
    pub fn goes_on(self, after: &str) -> bool {
        after.chars().next().is_some_and(|c| c != '-' && self.is_letter(c))
    }

    /// A part of a longer text, without the words that are cut off at its start or its end.
    pub fn whole(self, text: &str, is_start_cut: bool, is_end_cut: bool) -> &str {
        let text = if is_start_cut { text.trim_start_matches(|c| self.is_letter(c)) } else { text };
        if is_end_cut { text.trim_end_matches(|c| self.is_letter(c)) } else { text }
    }

    /// The words of a text, and where they start.
    fn words(self, text: &str) -> impl Iterator<Item = (usize, &str)> {
        let mut rest = 0;
        std::iter::from_fn(move || {
            let start = rest + text[rest..].find(|c| self.is_letter(c))?;
            let end = text[start..].find(|c| !self.is_letter(c)).map_or(text.len(), |len| start + len);
            rest = end;
            Some((start, end))
        })
        .map(move |(start, end)| {
            let word = text[start..end].trim_start_matches('-');
            (end - word.len(), word.trim_end_matches('-'))
        })
        .filter(|(_, word)| !word.is_empty() && !word.starts_with(char::is_numeric))
    }
}

/// How well a word goes with what is written, the smallest is the best: one that starts with the same small and capital
/// letters, and then one that is near. `None` if it doesn't start like that at all.
fn fit(word: &str, typed: &str) -> Option<bool> {
    if word.starts_with(typed) {
        return Some(false);
    }
    let mut letters = word.chars().flat_map(char::to_lowercase);
    typed.chars().flat_map(char::to_lowercase).all(|c| letters.next() == Some(c)).then_some(true)
}

/// Looks for words that go on from the `typed` one, which `before` ends with. The best ones are first. `before` and
/// `after` are what is around the caret. `language` are the words of the language, and with `is_loose` it doesn't matter
/// to it whether they are written in capitals. The common ones of them are first. With `is_exact`, they are those that
/// belong right there, and so better than others.
pub fn suggest<'a>(
    letters: Letters, before: &str, after: &str, typed: &str, language: impl Iterator<Item = &'a str>,
    is_loose: bool, is_exact: bool,
) -> Vec<Suggestion> {
    let least = typed.chars().count() + 1;
    // How well each one fits: the letters, and how far it is.
    let mut best: HashMap<&str, (bool, usize)> = HashMap::new();
    let mut look_at = |word, distance: usize| {
        let Some(is_other) = fit(word, typed) else { return };
        if word.len() <= LONGEST && word.chars().take(least).count() == least {
            let known = best.entry(word).or_insert((is_other, distance));
            known.1 = known.1.min(distance);
        }
    };
    // Without the word that is being written, on both sides of the caret.
    let above = &before[..before.len() - typed.len()];
    let end = after.find(|c| !letters.is_letter(c)).unwrap_or(after.len());
    for (start, word) in letters.words(above) {
        look_at(word, above.len() - start);
    }
    for (start, word) in letters.words(&after[end..]) {
        look_at(word, end + start);
    }
    let is_loud = is_loose && typed.chars().count() > 1 && !typed.chars().any(char::is_lowercase);
    let language: Vec<String> = language
        .filter(|word| letters.words(word).next() == Some((0, *word)))
        .map(|word| if is_loud { word.to_uppercase() } else { word.to_string() })
        .collect();
    let mut places = HashMap::new();
    for (place, word) in language.iter().enumerate() {
        places.entry(word.as_str()).or_insert(place);
        look_at(word, usize::MAX);
    }
    let mut found: Vec<_> = best.into_iter().map(|fits| (fits, places.get(fits.0))).collect();
    found.sort_unstable_by_key(|((word, (is_other, distance)), place)| {
        (*is_other, is_exact && place.is_none(), *distance, place.copied(), *word)
    });
    found.truncate(MOST);
    let words = found.into_iter();
    words.map(|((word, _), place)| Suggestion { word: word.to_string(), is_language: place.is_some() }).collect()
}
