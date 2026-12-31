//! Finding names in a list while typing, and what a word is.

/// The places of the names that match, best first: names that start with `query`, then those
/// where every word of it starts a word, then those that hold every word somewhere.
pub fn search<T: AsRef<str>>(names: &[T], query: &str) -> Vec<usize> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let joined = words.concat();
    let rank = |name: &str| {
        let name = name.to_lowercase();
        let starts_word = |word: &&str| {
            name.split(|c: char| !c.is_alphanumeric()).any(|part| part.starts_with(*word))
        };
        if name.starts_with(&words.join(" ")) {
            Some(0)
        } else if words.iter().all(starts_word) {
            Some(1)
        } else if words.iter().all(|word| name.contains(word)) || name.replace(' ', "").contains(&joined) {
            Some(2)
        } else {
            None
        }
    };
    let mut found: Vec<(i32, usize)> =
        names.iter().enumerate().filter_map(|(index, name)| Some((rank(name.as_ref())?, index))).collect();
    found.sort_unstable();
    found.into_iter().map(|(_, index)| index).collect()
}

/// Whether a text is one word or name, in any language.
pub fn is_word(text: &str) -> bool {
    let is_part = |c: char| match c {
        '\0'..='\x7f' => c.is_ascii_alphanumeric() || c == '_',
        // These join letters in some languages.
        '\u{200c}' | '\u{200d}' => true,
        // Quotes, dashes and the like, and those of Chinese and Japanese.
        '\u{80}'..='\u{bf}' | '\u{2000}'..='\u{206f}' | '\u{3000}'..='\u{303f}' => matches!(c, 'ª' | 'µ' | 'º'),
        _ => !c.is_whitespace(),
    };
    !text.is_empty() && text.chars().all(is_part)
}
