//! Which writing system the letters of a text belong to, so that each can have a font of its own.
use std::ops::Range;

pub struct Script {
    /// For the settings file.
    pub key: &'static str,
    /// The languages written with it.
    pub name: &'static str,
    /// The name in the language itself, which also shows how a font looks.
    pub sample: &'static str,
    /// The first and last letters of its blocks in Unicode.
    ranges: &'static [(u32, u32)],
}

const fn script(
    key: &'static str, name: &'static str, sample: &'static str, ranges: &'static [(u32, u32)],
) -> Script {
    Script { key, name, sample, ranges }
}

/// Chinese characters, which are also used for Japanese.
const HAN: [(u32, u32); 8] = [
    (0x2E80, 0x2FDF), (0x3000, 0x303F), (0x3200, 0x33FF), (0x3400, 0x4DBF), (0x4E00, 0x9FFF), (0xF900, 0xFAFF),
    (0xFE30, 0xFE4F), (0x20000, 0x323AF),
];

pub const SCRIPTS: [Script; 25] = [
    script("ethiopic", "Amharic, Tigrinya", "አማርኛ", &[(0x1200, 0x139F), (0x2D80, 0x2DDF), (0xAB00, 0xAB2F)]),
    script("arabic", "Arabic, Persian, Urdu", "العربية", &[
        (0x0600, 0x06FF), (0x0750, 0x077F), (0x0870, 0x08FF), (0xFB50, 0xFDFF), (0xFE70, 0xFEFE),
    ]),
    script("armenian", "Armenian", "Հայերեն", &[(0x0530, 0x058F), (0xFB13, 0xFB17)]),
    script("bengali", "Bengali, Assamese", "বাংলা", &[(0x0980, 0x09FF)]),
    script("burmese", "Burmese", "မြန်မာ", &[(0x1000, 0x109F), (0xA9E0, 0xA9FF), (0xAA60, 0xAA7F)]),
    script("chinese", "Chinese", "中文", &[
        HAN[0], HAN[1], HAN[2], HAN[3], HAN[4], HAN[5], HAN[6], HAN[7], (0x3100, 0x312F), (0x31A0, 0x31BF),
        (0xFF00, 0xFFEF),
    ]),
    script("georgian", "Georgian", "ქართული", &[(0x10A0, 0x10FF), (0x1C90, 0x1CBF), (0x2D00, 0x2D2F)]),
    script("greek", "Greek", "Ελληνικά", &[(0x0370, 0x03FF), (0x1F00, 0x1FFF)]),
    script("gujarati", "Gujarati", "ગુજરાતી", &[(0x0A80, 0x0AFF)]),
    script("hebrew", "Hebrew", "עברית", &[(0x0590, 0x05FF), (0xFB1D, 0xFB4F)]),
    script("devanagari", "Hindi, Marathi, Nepali", "हिन्दी", &[(0x0900, 0x097F), (0xA8E0, 0xA8FF)]),
    script("japanese", "Japanese", "日本語", &[
        (0x3040, 0x30FF), (0x31F0, 0x31FF), HAN[0], HAN[1], HAN[2], HAN[3], HAN[4], HAN[5], HAN[6], HAN[7],
        (0xFF00, 0xFFEF),
    ]),
    script("kannada", "Kannada", "ಕನ್ನಡ", &[(0x0C80, 0x0CFF)]),
    script("khmer", "Khmer", "ខ្មែរ", &[(0x1780, 0x17FF), (0x19E0, 0x19FF)]),
    script("korean", "Korean", "한국어", &[(0x1100, 0x11FF), (0x3130, 0x318F), (0xA960, 0xA97F), (0xAC00, 0xD7FF)]),
    script("lao", "Lao", "ລາວ", &[(0x0E80, 0x0EFF)]),
    script("malayalam", "Malayalam", "മലയാളം", &[(0x0D00, 0x0D7F)]),
    script("odia", "Odia", "ଓଡ଼ିଆ", &[(0x0B00, 0x0B7F)]),
    script("gurmukhi", "Punjabi", "ਪੰਜਾਬੀ", &[(0x0A00, 0x0A7F)]),
    script("cyrillic", "Russian, Ukrainian, Bulgarian", "Русский", &[
        (0x0400, 0x052F), (0x1C80, 0x1C8F), (0x2DE0, 0x2DFF), (0xA640, 0xA69F),
    ]),
    script("sinhala", "Sinhala", "සිංහල", &[(0x0D80, 0x0DFF)]),
    script("tamil", "Tamil", "தமிழ்", &[(0x0B80, 0x0BFF), (0x11FC0, 0x11FFF)]),
    script("telugu", "Telugu", "తెలుగు", &[(0x0C00, 0x0C7F)]),
    script("thai", "Thai", "ไทย", &[(0x0E00, 0x0E7F)]),
    script("tibetan", "Tibetan", "བོད་ཡིག", &[(0x0F00, 0x0FFF)]),
];

/// The first letter of all these scripts. Most text is before it.
const FIRST: u16 = 0x0370;

/// The place in `SCRIPTS` of the one with this key.
pub fn find(key: &str) -> Option<usize> {
    SCRIPTS.iter().position(|script| script.key == key)
}

impl Script {
    /// Letters that show how much room this script needs above and below a line, each on its own.
    pub fn tall_letters(&self) -> String {
        let (first, last) = self.ranges[0];
        let letters = (first..=last).take(128).filter_map(char::from_u32);
        self.sample.chars().chain(letters).flat_map(|letter| [letter, ' ']).chain(self.sample.chars()).collect()
    }

    fn has(&self, letter: u32) -> bool {
        self.ranges.iter().any(|(first, last)| (*first..=*last).contains(&letter))
    }
}

/// The place of the first script in the text, near its start.
pub fn first_in(text: &str) -> Option<usize> {
    let others = text.chars().take(1_000_000).map(|letter| letter as u32).filter(|letter| *letter >= FIRST as u32);
    others.into_iter().find_map(|letter| SCRIPTS.iter().position(|script| script.has(letter)))
}

/// Whether a letter belongs to whatever is before it: accents, joiners, and signs that several scripts share.
fn follows(letter: u32) -> bool {
    matches!(letter, 0x0300..=0x036F | 0x0964..=0x0965 | 0x200C..=0x200D | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF)
}

/// Where the letters of the scripts in `chosen` are, with the place in `chosen`. The text and the places are
/// in UTF-16. If two scripts have the same letters, the first one gets them.
pub fn runs(text: &[u16], chosen: &[usize]) -> Vec<(Range<usize>, usize)> {
    let mut runs: Vec<(Range<usize>, usize)> = Vec::new();
    if chosen.is_empty() || text.iter().all(|unit| *unit < FIRST) {
        return runs;
    }
    let mut at = 0;
    for letter in char::decode_utf16(text.iter().copied()) {
        let letter = letter.map_or(0, |letter| letter as u32);
        let len = if letter > 0xFFFF { 2 } else { 1 };
        let is_next = runs.last().is_some_and(|(run, _)| run.end == at);
        if is_next && follows(letter) {
            runs.last_mut().unwrap().0.end = at + len;
        } else {
            if let Some(index) = chosen.iter().position(|script| SCRIPTS[*script].has(letter)) {
                match runs.last_mut() {
                    Some((run, last)) if is_next && *last == index => run.end = at + len,
                    _ => runs.push((at..at + len, index)),
                }
            }
        }
        at += len;
    }
    runs
}
