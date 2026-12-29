//! Finds files by letters in their names.
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

struct File {
    folder: usize,
    name: OsString,
    /// The name in small letters.
    small: String,
}

struct Folder {
    path: PathBuf,
    /// The path in small letters, with `/` after each part.
    small: String,
}

/// All files of a folder and of those in it.
#[derive(Default)]
pub struct Files {
    folders: Vec<Folder>,
    files: Vec<File>,
    /// Whether there are more than were looked at.
    pub is_cut: bool,
}

/// How well a name fits, the best first.
#[derive(Clone, Copy)]
enum Rank {
    Whole,
    Start,
    StartOfWord,
    Inside,
}

impl Files {
    /// Adds a folder with its path below the first one, and returns its number.
    pub fn add_folder(&mut self, path: PathBuf) -> usize {
        let small = path.iter().map(|part| part.to_string_lossy().to_lowercase() + "/").collect();
        self.folders.push(Folder { path, small });
        self.folders.len() - 1
    }

    pub fn add(&mut self, folder: usize, name: OsString) {
        let small = name.to_string_lossy().to_lowercase();
        self.files.push(File { folder, name, small });
    }

    /// Those with the same key stay in the order in which they were added.
    pub fn sort_by_key<K: Ord>(&mut self, key: impl Fn(&OsStr) -> K) {
        self.files.sort_by_cached_key(|file| key(&file.name));
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn path(&self, file: usize) -> PathBuf {
        let file = &self.files[file];
        self.folders[file.folder].path.join(&file.name)
    }

    /// The files that have all typed words in their names, the best ones first. A word with a slash can also begin in
    /// the names of the folders.
    pub fn find(&self, typed: &str) -> Vec<usize> {
        let typed = typed.to_lowercase().replace('\\', "/");
        let words: Vec<&str> = typed.split_whitespace().collect();
        let mut found: [Vec<usize>; 4] = Default::default();
        for (index, file) in self.files.iter().enumerate() {
            if let Some(rank) = self.rank(file, &words) {
                found[rank as usize].push(index);
            }
        }
        found.concat()
    }

    fn rank(&self, file: &File, words: &[&str]) -> Option<Rank> {
        let is_there = |word: &&str| {
            if word.contains('/') {
                format!("/{}{}", self.folders[file.folder].small, file.small).contains(*word)
            } else {
                file.small.contains(*word)
            }
        };
        if !words.iter().all(is_there) {
            return None;
        }
        // Of a word with a slash, only what is behind it can be in the name.
        let first = words.first().map_or("", |word| word.rsplit('/').next().unwrap_or(word));
        let dot = file.small.rfind('.').filter(|&dot| dot > 0);
        let stem = &file.small[..dot.unwrap_or(file.small.len())];
        Some(if first == file.small || first == stem {
            Rank::Whole
        } else if file.small.starts_with(first) {
            Rank::Start
        } else if file.small.match_indices(first).any(|(place, _)| file.starts_word(place)) {
            Rank::StartOfWord
        } else {
            Rank::Inside
        })
    }
}

impl File {
    /// Whether a word starts at this place of the name, as in `app-main` or `AppMain`.
    fn starts_word(&self, place: usize) -> bool {
        if self.small[..place].chars().next_back().is_none_or(|before| !before.is_alphanumeric()) {
            return true;
        }
        let name = self.name.to_string_lossy();
        // Some letters are longer when they are small, and then the places differ.
        if name.len() != self.small.len() || !name.is_char_boundary(place) {
            return false;
        }
        let before = name[..place].chars().next_back();
        name[place..].starts_with(char::is_uppercase) && before.is_some_and(|before| !before.is_uppercase())
    }
}
