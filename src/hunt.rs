//! Looks for a text in all files of a folder, on threads of their own.
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use mdcore::explorer::is_reachable;
use mdcore::folder_search::{Found, Query};
use mdcore::ignore::{self, Ignored};
use mdcore::text;
use windows::Win32::Foundation::HWND;

use crate::file_work::long;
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
const REPOSITORY: &str = ".git";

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
    /// Whether the folder has more files than are looked at.
    pub is_vast: bool,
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
    let work = move || work(&job, &stop, LIMIT, MOST, |catch| send(window, message, catch));
    if std::thread::Builder::new().spawn(work).is_err() {
        // Without a thread nothing is found, but the wait has an end.
        send(window, message, Catch { number, is_done: true, ..Default::default() });
    }
    walk
}

/// Tells nothing more once it was stopped.
fn work(job: &Job, stop: &AtomicBool, limit: usize, most: usize, mut tell: impl FnMut(Catch)) {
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
    let end = each_file(job, stop, most, &mut has_skipped, |path| {
        paths.push(path);
        paths.len() < TOGETHER || look(&mut paths)
    });
    let is_cut = end == End::Enough || !look(&mut paths);
    if !stop.load(Ordering::Relaxed) {
        tell(Catch { is_done: true, is_cut, is_vast: end == End::Vast, has_skipped, ..catch });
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
    // With its long name, Windows doesn't take `com1.txt` for a plug of the computer, where it could wait for ever.
    let mut file = File::open(PathBuf::from(long(path).to_os_string()))?;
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

/// Why no more files are looked at.
#[derive(PartialEq)]
enum End {
    All,
    Vast,
    /// There are enough matches, or nobody waits for them any more.
    Enough,
}

/// Goes through the files that the tree would show if all folders were open, from the top, as long as `use_file`
/// returns true, and for no more than `most` files and folders.
fn each_file(
    job: &Job, stop: &AtomicBool, most: usize, has_skipped: &mut bool, mut use_file: impl FnMut(PathBuf) -> bool,
) -> End {
    enum Next {
        Folder(PathBuf, Ignored),
        File(PathBuf),
    }
    let above = if job.shows_ignored { Ignored::default() } else { rules_above(&job.root) };
    let mut waiting = vec![Next::Folder(job.root.clone(), above)];
    let mut left = most;
    while let Some(next) = waiting.pop() {
        if stop.load(Ordering::Relaxed) {
            return End::Enough;
        }
        if left == 0 {
            return End::Vast;
        }
        left -= 1;
        let (folder, mut ignored) = match next {
            Next::File(path) if use_file(path.clone()) => continue,
            Next::File(_) => return End::Enough,
            Next::Folder(path, ignored) => (path, ignored),
        };
        let mut entries = list(&folder).unwrap_or_default();
        let has = |name: &str| entries.iter().any(|listed| listed.entry.name.eq_ignore_ascii_case(name));
        let (has_rules, is_repository) = (has(RULES), has(REPOSITORY));
        // Links to folders can lead in circles. One to a file can lead to another computer, which would get the name
        // of the user and a proof of the password, only because a folder from somebody else has it.
        // To read a file that is only online would download it.
        entries.retain(|listed| {
            (job.shows_hidden || !listed.entry.is_hidden)
                // To replace something in there would damage the repository.
                && !listed.entry.name.eq_ignore_ascii_case(REPOSITORY)
                && !listed.is_link
                && (listed.entry.is_folder || !listed.is_online)
                // Windows would take another file for it.
                && is_reachable(Path::new(&listed.entry.name))
        });
        if !job.shows_ignored {
            if is_repository {
                // The rules of the one around it don't count there.
                ignored = Ignored::default();
            }
            if has_rules {
                ignored = with_rules_in(&folder, ignored);
            }
            let count = entries.len();
            entries.retain(|listed| {
                let is_out = || ignored.has(&folder.join(&listed.entry.name), listed.entry.is_folder);
                stop.load(Ordering::Relaxed) || !is_out()
            });
            *has_skipped |= entries.len() < count;
        }
        entries.sort_by_cached_key(|listed| (!listed.entry.is_folder, order(&listed.entry.name)));
        // The first one is taken from the end.
        waiting.extend(entries.into_iter().rev().map(|listed| {
            let path = folder.join(listed.entry.name);
            if listed.entry.is_folder { Next::Folder(path, ignored.clone()) } else { Next::File(path) }
        }));
    }
    End::All
}

/// These rules, and those of a folder itself.
fn with_rules_in(folder: &Path, ignored: Ignored) -> Ignored {
    let path = folder.join(RULES);
    // Not that of a link, as with all other files.
    let is_fine = |about: std::fs::Metadata| {
        about.is_file() && about.len() <= ignore::MOST as u64 && !is_online(about.file_attributes())
    };
    if !std::fs::symlink_metadata(&path).is_ok_and(is_fine) {
        return ignored;
    }
    std::fs::read(&path).map_or(ignored.clone(), |bytes| ignored.with(folder, &String::from_utf8_lossy(&bytes)))
}

fn is_repository(folder: &Path) -> bool {
    std::fs::symlink_metadata(folder.join(REPOSITORY)).is_ok()
}

/// The rules of the folders above one, if it is in a repository.
fn rules_above(root: &Path) -> Ignored {
    let Some(count) = root.ancestors().position(is_repository) else { return Ignored::default() };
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
        let above = std::mem::take(&mut ignored);
        ignored = with_rules_in(&folder, if is_repository(&folder) { Ignored::default() } else { above });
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
        work(job, &AtomicBool::new(false), limit, MOST, |catch| {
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
        work(&bom, &AtomicBool::new(false), LIMIT, MOST, |catch| {
            for (path, found) in catch.files.iter().filter(|(path, _)| path.ends_with("bom.txt")) {
                assert!(path.exists());
                at = found.lines[0].at;
            }
        });
        assert_eq!(at, 0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_git_has_is_never_searched() {
        let files: [(&str, &[u8]); 4] =
            [(".git/HEAD", b"city"), ("in/.git", b"city"), (".env.txt", b"city"), ("node_modules/a.js", b"city")];
        let dir = folder("hunt-git", &files);
        let job = Job { shows_hidden: true, ..job(&dir, "city") };
        assert_eq!(found(&job, LIMIT).0, named(&[("node_modules/a.js", 1), (".env.txt", 1)]));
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
            work(job, &AtomicBool::new(false), LIMIT, MOST, |catch| has_skipped |= catch.has_skipped);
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
    fn a_repository_in_another_one_has_its_own_rules() {
        let dir = folder("hunt-inner", &[
            (".gitignore", b"*.log"), ("a.log", b"city"), ("in/.git/x", b""), ("in/.gitignore", b"*.txt"),
            ("in/b.log", b"city"), ("in/b.txt", b"city"),
        ]);
        assert_eq!(found(&job(&dir, "city"), LIMIT).0, named(&[("in/b.log", 1)]));
        assert!(!is_ignored(&dir, &dir.join("in/b.log")) && is_ignored(&dir, &dir.join("in/b.txt")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn names_that_mean_something_else_to_windows() {
        let dir = folder("hunt-names", &[("a.txt", b"city")]);
        for name in ["a.txt ", "com1.txt", "aux"] {
            std::fs::write(PathBuf::from(long(&dir).to_os_string()).join(name), b"city town").unwrap();
        }
        assert_eq!(found(&job(&dir, "city"), LIMIT).0, named(&[("a.txt", 1), ("aux", 1), ("com1.txt", 1)]));
        assert_eq!(found(&job(&dir, "town"), LIMIT).0, named(&[("aux", 1), ("com1.txt", 1)]));
        std::fs::remove_dir_all(long(&dir).to_os_string()).unwrap();
    }

    #[test]
    fn in_a_vast_folder_it_says_that_there_is_more() {
        let dir = folder("hunt-vast", &[("a.txt", b"city"), ("b.txt", b"town"), ("c.txt", b"city")]);
        let look = |most| {
            let (mut count, mut last) = (0, None);
            work(&job(&dir, "city"), &AtomicBool::new(false), LIMIT, most, |catch| {
                count += catch.files.len();
                last = Some((count, catch.is_vast, catch.is_cut));
            });
            last.unwrap()
        };
        // The folder itself counts too.
        assert_eq!((look(3), look(4)), ((1, true, false), (2, false, false)));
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
        work(&job(&dir, "city"), &AtomicBool::new(true), LIMIT, MOST, |_| panic!("it was stopped"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
