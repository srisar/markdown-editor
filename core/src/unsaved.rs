//! Text that wasn't saved when the program was closed. Each has a file of its own, which says at its start what is known
//! about it.
use std::time::{Duration, SystemTime};

use crate::languages::Kind;
use crate::settings::Spot;
use crate::text::Encoding;

/// The first line of such a file.
const FIRST: &str = "Stryk keeps text here that wasn't saved yet.";

const ENCODINGS: [(&str, Encoding); 5] = [
    ("utf-8", Encoding::Utf8),
    ("utf-8-bom", Encoding::Utf8Bom),
    ("utf-16-le", Encoding::Utf16Le),
    ("utf-16-be", Encoding::Utf16Be),
    ("windows-1252", Encoding::Windows1252),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    /// The file that it is for. A new document has none.
    pub path: Option<String>,
    pub kind: Kind,
    pub encoding: Encoding,
    pub saved_encoding: Encoding,
    /// Which version of the file the changes were made to: when it was written, and its length.
    pub stamp: Option<(SystemTime, u64)>,
    pub spot: Spot,
    /// Which tab it was, and whether that was in front.
    pub place: usize,
    pub is_front: bool,
}

impl Head {
    /// All of the file for a text.
    pub fn write(&self, text: &str) -> String {
        let mut out = format!("{FIRST}\n");
        if let Some(path) = &self.path {
            out += &format!("path={path}\n");
        }
        let name = |encoding| ENCODINGS.iter().find(|(_, other)| *other == encoding).map_or("", |(name, _)| name);
        out += &format!("kind={}\n", self.kind.name());
        out += &format!("encoding={}\nsaved_encoding={}\n", name(self.encoding), name(self.saved_encoding));
        if let Some((time, len)) = self.stamp {
            let time = time.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
            out += &format!("stamp={}:{}:{len}\n", time.as_secs(), time.subsec_nanos());
        }
        out += &format!("at={}\nplace={}\nfront={}\n\n", self.spot, self.place, self.is_front as u8);
        out + text
    }

    /// What such a file says, and its text. `None` if it is another file.
    pub fn read(file: &str) -> Option<(Head, &str)> {
        let mut head = Head {
            path: None,
            kind: Kind::Plain,
            encoding: Encoding::Utf8,
            saved_encoding: Encoding::Utf8,
            stamp: None,
            spot: Spot::default(),
            place: 0,
            is_front: false,
        };
        let mut rest = file.strip_prefix(FIRST)?.strip_prefix('\n')?;
        loop {
            let (line, after) = rest.split_once('\n')?;
            rest = after;
            if line.is_empty() {
                return Some((head, rest));
            }
            let (key, value) = line.split_once('=').unwrap_or_default();
            let encoding = ENCODINGS.iter().find(|(name, _)| *name == value).map_or(Encoding::Utf8, |(_, it)| *it);
            match key {
                "path" => head.path = Some(value.to_string()),
                "kind" => head.kind = Kind::named(value).unwrap_or(Kind::Plain),
                "encoding" => head.encoding = encoding,
                "saved_encoding" => head.saved_encoding = encoding,
                "stamp" => head.stamp = stamp(value),
                "at" => head.spot = Spot::read(value),
                "place" => head.place = value.parse().unwrap_or(0),
                "front" => head.is_front = value == "1",
                _ => {}
            }
        }
    }
}

fn stamp(value: &str) -> Option<(SystemTime, u64)> {
    let mut parts = value.split(':');
    let time = Duration::new(parts.next()?.parse().ok()?, parts.next()?.parse::<u32>().ok()?.min(999_999_999));
    Some((SystemTime::UNIX_EPOCH.checked_add(time)?, parts.next()?.parse().ok()?))
}

/// The tabs to open again, and which goes in front: `Ok` is one of the `files` that were open, and `Err` one of the
/// texts, which takes the place of its file. `files` has none for documents without a name.
pub fn in_order(files: &[String], front: usize, heads: &[Head]) -> (Vec<Result<usize, usize>>, usize) {
    let mut tabs: Vec<Result<usize, usize>> = (0..files.len()).map(Ok).collect();
    let mut others: Vec<usize> = Vec::new();
    for (index, head) in heads.iter().enumerate() {
        match files.iter().position(|file| Some(file) == head.path.as_ref()) {
            Some(place) if tabs[place].is_ok() => tabs[place] = Err(index),
            _ => others.push(index),
        }
    }
    let mut in_front = tabs.get(front).copied();
    others.sort_by_key(|index| heads[*index].place);
    for index in others {
        tabs.insert(heads[index].place.min(tabs.len()), Err(index));
    }
    if let Some(index) = heads.iter().position(|head| head.is_front) {
        in_front = Some(Err(index));
    }
    let front = in_front.and_then(|front| tabs.iter().position(|tab| *tab == front)).unwrap_or(0);
    (tabs, front)
}
