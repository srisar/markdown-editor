//! The words of the texts in other tabs, which are suggested as well. A thread of its own collects them, so that a drive
//! that is slow or gone doesn't hold up the writing.
use std::fs::File;
use std::io::{self, Read};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use mdcore::completion::Letters;
use mdcore::text;
use mdcore::unsaved::Head;

use crate::file_work::long;
use crate::files::is_far;
use crate::folder::is_online;

/// How much of a text is looked at, in bytes.
const PART: usize = 1 << 20;
/// How many words of each text there are at most. They are looked through with each letter.
const MOST: usize = 5000;

/// The words of a tab, once they are known.
pub type Words = Arc<OnceLock<Vec<String>>>;

/// Where the text of a tab is.
pub enum Place {
    Unsaved(Arc<str>),
    File(PathBuf),
    /// A text that wasn't saved last time, in a file of the program.
    Kept(PathBuf),
}

/// What to do for a tab.
pub struct Job {
    pub place: Place,
    pub letters: Letters,
    pub words: Words,
}

/// Collects the words. Returns false if that isn't possible now.
pub fn start(mut jobs: Vec<Job>) -> bool {
    let work = move || {
        // Another computer may never answer, so those are last.
        jobs.sort_by_cached_key(|job| matches!(&job.place, Place::File(path) if is_far(path)));
        for Job { place, letters, words } in jobs {
            // What can't be read has no words.
            let _ = words.set(read(&place, letters).unwrap_or_default());
        }
    };
    std::thread::Builder::new().spawn(work).is_ok()
}

fn read(place: &Place, letters: Letters) -> io::Result<Vec<String>> {
    let words = |text: &str, is_cut: bool| {
        let part = &text[..text.floor_char_boundary(PART)];
        letters.most_used(letters.whole(part, false, is_cut || part.len() < text.len()), MOST)
    };
    Ok(match place {
        Place::Unsaved(text) => words(text, false),
        Place::Kept(file) => {
            let content = std::fs::read_to_string(file)?;
            Head::read(&content).map_or(Vec::new(), |(_, text)| words(text, false))
        }
        Place::File(path) => {
            let (text, is_cut) = start_of(path)?;
            words(&text, is_cut)
        }
    })
}

/// The start of a text file, and whether there is more.
fn start_of(path: &Path) -> io::Result<(String, bool)> {
    let path = PathBuf::from(long(path).to_os_string());
    // To read a file that is only online would download it.
    if is_online(std::fs::metadata(&path)?.file_attributes()) {
        return Ok(Default::default());
    }
    let mut bytes = Vec::new();
    File::open(&path)?.take(PART as u64).read_to_end(&mut bytes)?;
    if !text::is_text(&bytes) {
        return Ok(Default::default());
    }
    let is_cut = bytes.len() == PART;
    if let Err(error) = std::str::from_utf8(&bytes)
        && is_cut
        && error.error_len().is_none()
    {
        // Its last letter is cut in two. With that, it wouldn't be taken for UTF-8.
        bytes.truncate(error.valid_up_to());
    }
    Ok((text::decode(&bytes).0, is_cut))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LETTERS: Letters = Letters { dash: false };

    /// The words of a file with these bytes.
    fn words_of(name: &str, bytes: &[u8]) -> Vec<String> {
        let file = std::env::temp_dir().join(format!("stryk-words-{}-{name}", std::process::id()));
        std::fs::write(&file, bytes).unwrap();
        let words = read(&Place::File(file.clone()), LETTERS).unwrap();
        std::fs::remove_file(file).unwrap();
        words
    }

    #[test]
    fn words_of_files() {
        assert_eq!(words_of("utf8", "\u{FEFF}größer window größer".as_bytes()), ["größer", "window"]);
        assert_eq!(words_of("old", b"window gr\xF6\xDFer"), ["window", "größer"]);
        let wide: Vec<u8> = "\u{FEFF}window größer".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(words_of("wide", &wide), ["window", "größer"]);
        assert!(words_of("picture", b"PNG window\0\0width").is_empty());
        assert!(read(&Place::File("Z:/isn't/there.txt".into()), LETTERS).is_err());
    }

    #[test]
    fn only_the_start_of_a_large_file() {
        // The end is within the second word, and even within a letter of it.
        let mut text = format!("größer{}", " ".repeat(PART));
        text.truncate(PART - 5);
        text += "wideöwindow later";
        assert_eq!(words_of("large", text.as_bytes()), ["größer"]);
        let place = Place::Unsaved(text.into());
        assert_eq!(read(&place, LETTERS).unwrap(), ["größer"]);
    }

    #[test]
    fn all_tabs_get_their_words_even_if_one_cannot_be_read() {
        let place = [Place::File("Z:/isn't/there.txt".into()), Place::Unsaved("window".into())];
        let jobs = place.map(|place| Job { place, letters: LETTERS, words: Words::default() });
        let words: Vec<_> = jobs.iter().map(|job| job.words.clone()).collect();
        assert!(start(jobs.into()));
        assert_eq!(words.iter().map(|words| words.wait().len()).collect::<Vec<_>>(), [0, 1]);
    }
}
