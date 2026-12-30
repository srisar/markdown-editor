//! Looks for a text in all files of a folder, on threads of their own.
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use mdcore::folder_search::{Found, Query};
use mdcore::ignore::Ignored;
use mdcore::text;
use windows::Win32::Foundation::HWND;

use crate::folder::{MOST, Walk, is_online, list, order, send};

/// After this many matches it ends. More of them wouldn't help anyone.
pub const LIMIT: usize = 10_000;
/// Larger files are logs or data, and would take long.
pub const LARGEST: u64 = 20 << 20;
/// How many files are given to the threads at once.
const TOGETHER: usize = 256;
/// What was found is told no more often than this.
const GATHER: Duration = Duration::from_millis(80);
const RULES: &str = ".gitignore";
/// A larger file has no rules that anybody wrote.
const MOST_RULES: u64 = 1 << 20;

/// What to look for, and where.
pub struct Job {
    /// Counts the jobs, so that what one finds doesn't end up in the next.
    pub number: usize,
    pub root: PathBuf,
    pub shows_hidden: bool,
    /// Whether to look into what a `.gitignore` leaves out.
    pub shows_ignored: bool,
    pub query: Query,
    /// The texts of files with changes that aren't saved, by their paths in small letters.
    pub unsaved: HashMap<String, Arc<str>>,
}

/// Files with matches, in the order of the tree. More can follow until `is_done`.
#[derive(Default)]
pub struct Catch {
    /// That of the job.
    pub number: usize,
    pub files: Vec<(PathBuf, Found)>,
    pub is_done: bool,
    /// Whether there can be more matches.
    pub is_cut: bool,
    /// How many files were too large to look at.
    pub large: usize,
    /// Whether something was left out because of a `.gitignore`. Only known when it is done.
    pub has_skipped: bool,
}

/// Does the job until the result is dropped, and sends `message` to the window, each time with a `Box<Catch>` in
/// `lparam`.
pub fn start(window: HWND, message: u32, job: Job) -> Walk {
    let (window, stop) = (window.0 as isize, Arc::new(AtomicBool::new(false)));
    let (walk, number) = (Walk::new(stop.clone()), job.number);
    let work = move || work(&job, &stop, LIMIT, |catch| send(window, message, catch));
    if std::thread::Builder::new().spawn(work).is_err() {
        // Without a thread nothing is found, but the wait has an end.
        send(window, message, Catch { number, is_done: true, ..Default::default() });
    }
    walk
}

/// Tells nothing more once it was stopped.
fn work(job: &Job, stop: &AtomicBool, limit: usize, mut tell: impl FnMut(Catch)) {
    let count = std::thread::available_parallelism().map_or(4, |count| count.get().clamp(1, 8));
    let mut catch = Catch { number: job.number, ..Default::default() };
    let (mut matches, mut told) = (0, None::<Instant>);
    let mut paths = Vec::new();
    let mut look = |paths: &mut Vec<PathBuf>| {
        let found = look_at(paths, job, stop, count, limit - matches);
        for (path, looked) in paths.drain(..).zip(found) {
            match looked {
                Some(Looked::Found(found)) if found.count > 0 => {
                    matches += found.count;
                    catch.files.push((path, found));
                }
                Some(Looked::Found(_)) => {}
                Some(Looked::TooLarge) => catch.large += 1,
                // There are enough already.
                None => break,
            }
        }
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        if !catch.files.is_empty() && told.is_none_or(|told| told.elapsed() >= GATHER) {
            tell(std::mem::replace(&mut catch, Catch { number: job.number, ..Default::default() }));
            told = Some(Instant::now());
        }
        matches < limit
    };
    let mut has_skipped = false;
    let is_whole = each_file(job, stop, &mut has_skipped, |path| {
        paths.push(path);
        paths.len() < TOGETHER || look(&mut paths)
    });
    let is_whole = is_whole && look(&mut paths);
    if !stop.load(Ordering::Relaxed) {
        tell(Catch { is_done: true, is_cut: !is_whole, has_skipped, ..catch });
    }
}

enum Looked {
    Found(Found),
    TooLarge,
}

/// Looks at files on `count` threads. There is `None` for those after which there were `most` matches already.
fn look_at(paths: &[PathBuf], job: &Job, stop: &AtomicBool, count: usize, most: usize) -> Vec<Option<Looked>> {
    let slots: Vec<OnceLock<Looked>> = paths.iter().map(|_| OnceLock::new()).collect();
    let (next, matches) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let work = || {
        let mut bytes = Vec::new();
        // All matches so far are in files before the next one.
        while matches.load(Ordering::Relaxed) < most && !stop.load(Ordering::Relaxed) {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(path) = paths.get(index) else { return };
            // What can't be read has nothing that could be shown.
            let looked = look_in(path, job, most, &mut bytes).unwrap_or(Looked::Found(Found::default()));
            if let Looked::Found(found) = &looked {
                matches.fetch_add(found.count, Ordering::Relaxed);
            }
            let _ = slots[index].set(looked);
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..count.min(paths.len()) {
            // With fewer threads it only takes longer.
            let _ = std::thread::Builder::new().spawn_scoped(scope, work);
        }
        work();
    });
    slots.into_iter().map(OnceLock::into_inner).collect()
}

fn look_in(path: &Path, job: &Job, most: usize, bytes: &mut Vec<u8>) -> io::Result<Looked> {
    if !job.unsaved.is_empty()
        && let Some(text) = job.unsaved.get(&path.to_string_lossy().to_lowercase())
    {
        return Ok(Looked::Found(job.query.lines(text, most)));
    }
    const START: u64 = 8192;
    let mut file = File::open(path)?;
    bytes.clear();
    (&mut file).take(START).read_to_end(bytes)?;
    if !text::is_text(bytes) {
        return Ok(Looked::Found(Found::default()));
    }
    if bytes.len() as u64 == START {
        if file.metadata()?.len() > LARGEST {
            return Ok(Looked::TooLarge);
        }
        // It could grow meanwhile.
        file.take(LARGEST).read_to_end(bytes)?;
    }
    // Most are in UTF-8, and needn't be copied.
    let found = match std::str::from_utf8(bytes) {
        Ok(text) => job.query.lines(text.strip_prefix('\u{FEFF}').unwrap_or(text), most),
        Err(_) => job.query.lines(&text::decode(bytes).0, most),
    };
    Ok(Looked::Found(found))
}

/// Goes through the files that the tree would show if all folders were open, from the top, as long as `use_file`
/// returns true. Returns whether these were all.
fn each_file(
    job: &Job, stop: &AtomicBool, has_skipped: &mut bool, mut use_file: impl FnMut(PathBuf) -> bool,
) -> bool {
    enum Next {
        Folder(PathBuf, Ignored),
        File(PathBuf),
    }
    let above = if job.shows_ignored { Ignored::default() } else { rules_above(&job.root) };
    let mut waiting = vec![Next::Folder(job.root.clone(), above)];
    let mut left = MOST;
    while let Some(next) = waiting.pop() {
        if stop.load(Ordering::Relaxed) || left == 0 {
            return false;
        }
        left -= 1;
        let (folder, mut ignored) = match next {
            Next::File(path) if use_file(path.clone()) => continue,
            Next::File(_) => return false,
            Next::Folder(path, ignored) => (path, ignored),
        };
        let mut entries = list(&folder).unwrap_or_default();
        // Links to folders can lead in circles. One to a file can lead to another computer, which would get the name
        // of the user and a proof of the password, only because a folder from somebody else has it.
        // To read a file that is only online would download it.
        entries.retain(|listed| {
            (job.shows_hidden || !listed.entry.is_hidden)
                && !listed.is_link
                && (listed.entry.is_folder || !listed.is_online)
        });
        if !job.shows_ignored {
            if entries.iter().any(|listed| listed.entry.name.eq_ignore_ascii_case(RULES)) {
                ignored = with_rules_in(&folder, ignored);
            }
            let count = entries.len();
            entries.retain(|listed| !ignored.has(&folder.join(&listed.entry.name), listed.entry.is_folder));
            *has_skipped |= entries.len() < count;
        }
        entries.sort_by_cached_key(|listed| (!listed.entry.is_folder, order(&listed.entry.name)));
        // The first one is taken from the end.
        waiting.extend(entries.into_iter().rev().map(|listed| {
            let path = folder.join(listed.entry.name);
            if listed.entry.is_folder { Next::Folder(path, ignored.clone()) } else { Next::File(path) }
        }));
    }
    true
}

/// These rules, and those of a folder itself.
fn with_rules_in(folder: &Path, ignored: Ignored) -> Ignored {
    let path = folder.join(RULES);
    // Not that of a link, as with all other files.
    let is_fine = |about: std::fs::Metadata| {
        about.is_file() && about.len() <= MOST_RULES && !is_online(about.file_attributes())
    };
    if !std::fs::symlink_metadata(&path).is_ok_and(is_fine) {
        return ignored;
    }
    std::fs::read(&path).map_or(ignored.clone(), |bytes| ignored.with(folder, &String::from_utf8_lossy(&bytes)))
}

/// The rules of the folders above one, if it is in a repository.
fn rules_above(root: &Path) -> Ignored {
    let is_top = |folder: &Path| std::fs::symlink_metadata(folder.join(".git")).is_ok();
    let Some(count) = root.ancestors().position(is_top) else { return Ignored::default() };
    let mut folders: Vec<_> = root.ancestors().take(count + 1).collect();
    folders.reverse();
    let mut ignored = Ignored::default();
    for pair in folders.windows(2) {
        ignored = with_rules_in(pair[0], ignored);
        // Who opens a folder that is left out wants what is in it.
        if ignored.has(pair[1], true) {
            return Ignored::default();
        }
    }
    ignored
}

/// Whether a file is left out of the search in a folder because of a `.gitignore`.
pub fn is_ignored(root: &Path, path: &Path) -> bool {
    let Ok(below) = path.strip_prefix(root) else { return false };
    let (mut ignored, mut folder) = (rules_above(root), root.to_path_buf());
    below.iter().any(|name| {
        ignored = with_rules_in(&folder, std::mem::take(&mut ignored));
        folder.push(name);
        ignored.has(&folder, folder != path)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("stryk-{name}-{}", std::process::id()));
        for (file, content) in files {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
        dir
    }

    fn job(root: &Path, needle: &str) -> Job {
        let query = Query::new(needle, false, false).unwrap();
        Job { number: 7, root: root.into(), shows_hidden: false, shows_ignored: false, query, unsaved: HashMap::new() }
    }

    /// The names of the files with how many matches each has, and whether it was cut.
    fn found(job: &Job, limit: usize) -> (Vec<(String, usize)>, bool) {
        let (mut files, mut ends) = (Vec::new(), Vec::new());
        work(job, &AtomicBool::new(false), limit, |catch| {
            assert_eq!(catch.number, 7);
            for (path, found) in catch.files {
                let name = path.strip_prefix(&job.root).unwrap().to_string_lossy().replace('\\', "/");
                files.push((name, found.count));
            }
            if catch.is_done {
                ends.push(catch.is_cut);
            }
        });
        assert_eq!(ends.len(), 1);
        (files, ends[0])
    }

    fn named(files: &[(&str, usize)]) -> Vec<(String, usize)> {
        files.iter().map(|(name, count)| (name.to_string(), *count)).collect()
    }

    #[test]
    fn files_come_in_the_order_of_the_tree() {
        let units = "a city".encode_utf16().flat_map(u16::to_le_bytes);
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain(units).collect();
        let dir = folder("hunt-order", &[
            ("b10.txt", b"city"), ("b2.txt", b"City city"), ("src/z.rs", b"city"), ("src/deep/y.rs", b"city"),
            ("none.txt", b"town"), ("picture.png", b"\0city"), (".git/config", b"city"), ("utf16.txt", &utf16),
            ("old.txt", b"caf\xE9 city"), ("bom.txt", b"\xEF\xBB\xBFcity"),
        ]);
        let all = [
            ("src/deep/y.rs", 1), ("src/z.rs", 1), ("b2.txt", 2), ("b10.txt", 1), ("bom.txt", 1), ("old.txt", 1),
            ("utf16.txt", 1),
        ];
        assert_eq!(found(&job(&dir, "city"), LIMIT), (named(&all), false));
        // The mark at the start isn't a part of the line.
        let mut at = usize::MAX;
        let bom = Job { root: dir.clone(), ..job(&dir, "city") };
        work(&bom, &AtomicBool::new(false), LIMIT, |catch| {
            for (path, found) in catch.files.iter().filter(|(path, _)| path.ends_with("bom.txt")) {
                assert!(path.exists());
                at = found.lines[0].at;
            }
        });
        assert_eq!(at, 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_is_not_saved_counts() {
        let dir = folder("hunt-unsaved", &[("a.txt", b"city"), ("b.txt", b"town")]);
        let unsaved = |name: &str, text: &str| (dir.join(name).to_string_lossy().to_lowercase(), text.into());
        let unsaved = HashMap::from([unsaved("a.txt", "town"), unsaved("b.txt", "city city")]);
        assert_eq!(found(&Job { unsaved, ..job(&dir, "city") }, LIMIT).0, named(&[("b.txt", 2)]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_git_leaves_out_is_left_out() {
        let dir = folder("hunt-ignored", &[
            (".gitignore", b"/out/\n*.log\n"), ("a.log", b"city"), ("a.txt", b"city"), ("out/b.txt", b"city"),
            ("out/.gitignore", b"!b.txt"), ("src/.gitignore", b"!keep.log\n/gone.txt"), ("src/gone.txt", b"city"),
            ("src/keep.log", b"city"), ("src/out/c.txt", b"city"), ("src/x.log", b"city"),
        ]);
        let usual = job(&dir, "city");
        assert_eq!(found(&usual, LIMIT).0, named(&[("src/out/c.txt", 1), ("src/keep.log", 1), ("a.txt", 1)]));
        assert_eq!(found(&Job { shows_ignored: true, ..job(&dir, "city") }, LIMIT).0.len(), 7);
        let skipped = |job: &Job| {
            let mut has_skipped = false;
            work(job, &AtomicBool::new(false), LIMIT, |catch| has_skipped |= catch.has_skipped);
            has_skipped
        };
        assert!(skipped(&usual));
        assert!(!skipped(&Job { shows_ignored: true, ..job(&dir, "city") }));
        assert!(!skipped(&job(&dir.join("src/out"), "city")));
        for (name, is_out) in [("a.txt", false), ("src/x.log", true), ("src/keep.log", false), ("out/b.txt", true)] {
            assert_eq!(is_ignored(&dir, &dir.join(name)), is_out, "{name}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rules_above_the_folder_count_up_to_the_repository() {
        let dir = folder("hunt-above", &[
            (".gitignore", b"*.txt"), ("in/.git/x", b""), ("in/.gitignore", b"*.log\n/dist"),
            ("in/src/a.log", b"city"), ("in/src/a.txt", b"city"), ("in/dist/b.log", b"city"),
        ]);
        assert_eq!(found(&job(&dir.join("in/src"), "city"), LIMIT).0, named(&[("a.txt", 1)]));
        // If somebody opens a folder that is left out, it is because of what is in it.
        assert_eq!(found(&job(&dir.join("in/dist"), "city"), LIMIT).0, named(&[("b.log", 1)]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn links_are_not_followed() {
        let dir = folder("hunt-links", &[("in/a.txt", b"city"), ("out/b.txt", b"city")]);
        // Windows only lets some users make links.
        if std::os::windows::fs::symlink_file(dir.join("out/b.txt"), dir.join("in/link.txt")).is_ok() {
            assert_eq!(found(&job(&dir.join("in"), "city"), LIMIT).0, named(&[("a.txt", 1)]));
        } else {
            println!("no links here");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn it_ends_after_enough_and_when_it_is_stopped() {
        let names: Vec<_> = (100..900).map(|n| format!("{n}.txt")).collect();
        let files: Vec<_> = names.iter().map(|name| (&name[..], &b"city\ncity"[..])).collect();
        let dir = folder("hunt-many", &files);
        let (all, is_cut) = found(&job(&dir, "city"), LIMIT);
        assert_eq!((all.len(), is_cut), (800, false));
        assert!(all.is_sorted());
        let (first, is_cut) = found(&job(&dir, "city"), 9);
        assert_eq!((&first[..5], is_cut), (&all[..5], true));
        assert!(first.len() < 30, "{}", first.len());
        work(&job(&dir, "city"), &AtomicBool::new(true), LIMIT, |_| panic!("it was stopped"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
