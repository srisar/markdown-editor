//! The branches of a repository.
//!
//! Starting Git can take half a second, so they are remembered. Whether that is still right is seen in the files where
//! Git has its branches, without asking it.
use std::time::SystemTime;

use super::*;

/// The branches, the one with the latest commit first, or why they can't be read.
pub struct Branches {
    pub root: PathBuf,
    pub names: Result<Vec<String>, String>,
}

/// Sends `message` with a `Box<Branches>` in `lparam`.
pub fn ask(window: HWND, message: u32, root: PathBuf) {
    let window = window.0 as isize;
    let _ = std::thread::Builder::new().spawn(move || {
        let names = all(&root).map_err(|error| plain_answer(&error.to_string()));
        send(window, message, Branches { root, names });
    });
}

/// The files that change with the branches: their places, when they were written, and how long they are.
type Files = Vec<(PathBuf, SystemTime, u64)>;

pub(super) fn all(root: &Path) -> io::Result<Vec<String>> {
    static KNOWN: Mutex<Option<HashMap<PathBuf, (Files, Vec<String>)>>> = Mutex::new(None);
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let Looked { common, .. } = look_into(root)?;
    // Before the question, so that a change meanwhile is seen the next time.
    let files = files_of(&common).ok();
    if let Some(files) = &files
        && let Some((before, names)) = known().get_or_insert_default().get(&common)
        && before == files
    {
        return Ok(names.clone());
    }
    let list = ["for-each-ref", "--format=%(refname:lstrip=2)", "--sort=-committerdate", "refs/heads"];
    let answer = run(root, &[], &list)?;
    if !answer.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&answer.stderr).into_owned()));
    }
    let text = String::from_utf8_lossy(&answer.stdout);
    let names: Vec<String> = text.lines().filter(|name| !name.starts_with('-')).map(str::to_string).collect();
    if let Some(files) = files {
        known().get_or_insert_default().insert(common, (files, names.clone()));
    }
    Ok(names)
}

/// Fails if something is there that can't be looked at, such as a link to another place.
fn files_of(common: &Path) -> io::Result<Files> {
    let mut files = Files::new();
    // Git puts many branches into one file, and newer versions can have all of them in tables.
    for name in ["packed-refs", "reftable/tables.list"] {
        let path = common.join(name);
        match path.symlink_metadata() {
            Ok(about) => files.push((path, about.modified()?, about.len())),
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {}
            Err(error) => return Err(error),
        }
    }
    let mut folders = vec![common.join("refs").join("heads")];
    while let Some(folder) = folders.pop() {
        let inside = match std::fs::read_dir(folder) {
            // With tables, there is a file in its place.
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => continue,
            inside => inside?,
        };
        for entry in inside {
            let entry = entry?;
            let about = entry.metadata()?;
            if about.is_dir() {
                folders.push(entry.path());
            } else if about.is_file() {
                files.push((entry.path(), about.modified()?, about.len()));
            } else {
                return Err(io::Error::other("a link"));
            }
        }
    }
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{remove, repository};
    use super::*;

    #[test]
    fn what_is_remembered_is_never_out_of_date() {
        let Some(root) = repository("branches-new") else { return };
        let git = |arguments: &[&str]| {
            let who = ["user.name=Test".to_string(), "user.email=test@example.com".into()];
            assert!(run(&root, &who, arguments).unwrap().status.success(), "{arguments:?}");
        };
        let sorted = || {
            let mut names = all(&root).unwrap();
            names.sort();
            names
        };
        assert_eq!(sorted(), ["main"]);
        git(&["branch", "feature/deep/one"]);
        assert_eq!(sorted(), ["feature/deep/one", "main"]);
        // In one file now, and not each in its own.
        git(&["pack-refs", "--all"]);
        assert_eq!(sorted(), ["feature/deep/one", "main"]);
        git(&["branch", "two"]);
        git(&["branch", "-D", "feature/deep/one"]);
        assert_eq!(sorted(), ["main", "two"]);
        // The one with the latest commit is the first one.
        git(&["switch", "-q", "two"]);
        // Git only knows the second of a commit.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        git(&["commit", "-q", "--allow-empty", "-m", "Later"]);
        assert_eq!(all(&root).unwrap(), ["two", "main"]);
        remove(&root);
    }

    #[test]
    fn nothing_is_asked_while_nothing_changed() {
        let Some(root) = repository("branches-known") else { return };
        assert_eq!(all(&root).unwrap(), ["main"]);
        let files = files_of(&root.join(".git")).unwrap();
        assert!(files.iter().any(|(path, ..)| path.ends_with("refs/heads/main")), "{files:?}");
        // Much less than starting Git takes.
        let start = std::time::Instant::now();
        for _ in 0..20 {
            all(&root).unwrap();
        }
        assert!(start.elapsed().as_millis() < 400, "{:?}", start.elapsed());
        remove(&root);
    }
}
