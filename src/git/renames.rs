//! Tells Git that something in the folder got another name, as `git mv` does. Otherwise the old name is deleted for it,
//! and the new one is a file that it doesn't know.

use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use super::*;

/// Another program can use the repository just now. After so many tries, Git finds out about the new name only when
/// somebody tells it.
const TRIES: usize = 10;
const PAUSE: Duration = Duration::from_millis(200);

struct Rename {
    window: isize,
    message: u32,
    root: PathBuf,
    from: PathBuf,
    to: PathBuf,
}

/// Does it on a thread of its own, and then sends `message`. Several come one after the other, as the next one can be
/// about the same file.
pub fn renamed(window: HWND, message: u32, root: PathBuf, from: PathBuf, to: PathBuf) {
    static QUEUE: OnceLock<Mutex<Sender<Rename>>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (sender, all) = channel::<Rename>();
        // Without a thread nobody reads them, and then the old name is just deleted for Git.
        let _ = std::thread::Builder::new().spawn(move || {
            for Rename { window, message, root, from, to } in all {
                let turn = CHANGES.lock().unwrap_or_else(PoisonError::into_inner);
                let result = tell(&root, &from, &to);
                drop(turn);
                if result.is_ok() {
                    send(window, message, ());
                }
            }
        });
        Mutex::new(sender)
    });
    let rename = Rename { window: window.0 as isize, message, root, from, to };
    let _ = queue.lock().unwrap_or_else(PoisonError::into_inner).send(rename);
}

/// What `git update-index -z --index-info` has to know for the new name, from what `git ls-files -v -s -z` says about
/// the old one. There is nothing if Git doesn't know it, or if one of the files is better left alone.
fn new_entries(known: &str, from: &str, to: &str) -> Option<Vec<u8>> {
    let mut all = String::new();
    for entry in known.split_terminator('\0') {
        let (about, name) = entry.split_once('\t')?;
        let rest = name.strip_prefix(from).filter(|rest| rest.is_empty() || rest.starts_with('/'))?;
        // No conflict, no other repository, and nothing that Git was told not to look at.
        let &["H", mode, id, "0"] = about.split(' ').collect::<Vec<_>>().as_slice() else { return None };
        if mode == "160000" {
            return None;
        }
        // Without a mode, it is taken out.
        all += &format!("0 {}\t{name}\0{mode} {id}\t{to}{rest}\0", "0".repeat(id.len()));
    }
    (!all.is_empty()).then(|| all.into_bytes())
}

/// The text of the files stays as it is for Git: only what it knew already gets the new name.
fn tell(root: &Path, from: &Path, to: &Path) -> Result<(), String> {
    let name = |path: &Path| Some(path.strip_prefix(root).ok()?.to_str()?.replace('\\', "/"));
    let Some((from, to)) = name(from).zip(name(to)).filter(|(from, to)| !from.is_empty() && is_inside(to)) else {
        return Ok(());
    };
    // Nobody asked for Git here, so nothing that the repository names may start, as in `read`.
    let filters = check(root).map_err(|error| error.to_string())?;
    let known = |name: &str| -> Result<String, String> {
        let mut command = asking(root, &[], &["ls-files", "-v", "-s", "-z", "--", name]);
        // No name is meant to be a pattern.
        let answer = command.env("GIT_LITERAL_PATHSPECS", "1").output().map_err(|error| error.to_string())?;
        String::from_utf8(answer.stdout).map_err(|error| error.to_string())
    };
    // Whatever Git has under the new name stays as it is.
    let Some(entries) = new_entries(&known(&from)?, &from, &to).filter(|_| known(&to).is_ok_and(|it| it.is_empty()))
    else {
        return Ok(());
    };
    let mut is_free = may_change(root);
    for _ in 1..TRIES {
        if is_free.is_ok() {
            break;
        }
        std::thread::sleep(PAUSE);
        is_free = may_change(root);
    }
    is_free?;
    let answer = give(&mut asking(root, &[], &["update-index", "-z", "--index-info"]), &entries);
    let answer = answer.map_err(|error| why_not(error).to_string())?;
    if !answer.status.success() {
        return Err(String::from_utf8_lossy(&answer.stderr).into_owned());
    }
    // So that Git doesn't have to read all of them again for each question. It fails if one has changes, which is fine.
    // This would need the filters.
    if filters.is_empty() {
        refresh(root);
    }
    Ok(())
}

/// Returns false if a file has changes. Other repositories in this one are left out, as their files can lead anywhere.
fn refresh(root: &Path) -> bool {
    let arguments = ["update-index", "--ignore-submodules", "--refresh"];
    run(root, &[], &arguments).is_ok_and(|answer| answer.status.success())
}

#[cfg(test)]
mod tests {
    use super::super::tests::{remove, repository};
    use super::*;

    #[test]
    fn the_entries_of_a_folder() {
        let known = "H 100644 aaa 0\told/a.txt\0H 100755 bbb 0\told/in/b c.sh\0";
        let want = "0 000\told/a.txt\x00100644 aaa\tnew/a.txt\x000 000\told/in/b c.sh\x00100755 bbb\tnew/in/b c.sh\0";
        assert_eq!(new_entries(known, "old", "new"), Some(want.as_bytes().to_vec()));
        let one = "0 000\told\x00100644 aaa\tnew\0";
        assert_eq!(new_entries("H 100644 aaa 0\told\0", "old", "new"), Some(one.as_bytes().to_vec()));
        // Nothing, a conflict, a repository in it, and files that Git was told not to look at.
        let others = [
            "", "M 100644 aaa 2\told\0", "H 160000 aaa 0\told/sub\0", "h 100644 aaa 0\told\0", "S 100644 aaa 0\told\0",
        ];
        for known in others {
            assert_eq!(new_entries(known, "old", "new"), None, "{known}");
        }
        // Another name that only starts like this.
        assert_eq!(new_entries("H 100644 aaa 0\tolder.txt\0", "old", "new"), None);
    }

    #[test]
    fn a_new_name_starts_nothing() {
        let Some(root) = repository("renames-safe") else { return };
        let set = |name: &str, value: &str| {
            assert!(run(&root, &[], &["config", name, value]).unwrap().status.success());
        };
        assert!(run(&root, &[], &["reset", "-q", "--hard"]).unwrap().status.success());
        let mark = root.join("mark");
        std::fs::create_dir_all(root.join(".git/hooks")).unwrap();
        std::fs::write(root.join(".git/hooks/post-index-change"), "#!/bin/sh\necho x > mark\n").unwrap();
        let monitor = root.join(".git/monitor");
        std::fs::write(&monitor, "#!/bin/sh\necho x > mark\n").unwrap();
        set("core.fsmonitor", &monitor.to_string_lossy().replace('\\', "/"));
        set("filter.own.clean", "echo x > mark; cat");
        std::fs::write(root.join(".gitattributes"), "*.txt filter=own\n").unwrap();
        let (from, to) = (root.join("gone.txt"), root.join("new.txt"));
        std::fs::rename(&from, &to).unwrap();
        tell(&root, &from, &to).unwrap();
        assert!(!mark.exists());
        let name = |file: &Listed| (file.path == to).then_some(file.state);
        assert_eq!(read(&root).unwrap().listed.iter().find_map(name), Some(State::Renamed));
        // And nothing is asked in a repository that isn't safe.
        set("core.worktree", "//somewhere/else");
        assert!(tell(&root, &to, &from).is_err());
        remove(&root);
    }

    #[test]
    fn a_repository_in_this_one_is_not_looked_into() {
        let (Some(root), Some(inner)) = (repository("renames-outer"), repository("renames-inner")) else { return };
        let git = |arguments: &[&str]| assert!(run(&root, &[], arguments).unwrap().status.success(), "{arguments:?}");
        git(&["reset", "-q", "--hard"]);
        // Its file says where it is, and that could be on another computer. Git sees another commit if it looks there.
        std::fs::create_dir(root.join("sub")).unwrap();
        let place = inner.join(".git").to_string_lossy().replace('\\', "/");
        std::fs::write(root.join("sub/.git"), format!("gitdir: {place}\n")).unwrap();
        git(&["update-index", "--add", "--cacheinfo", &format!("160000,{},sub", "1".repeat(40))]);
        assert!(refresh(&root));
        remove(&root);
        remove(&inner);
    }

    #[test]
    fn git_knows_a_file_by_its_new_name() {
        let Some(root) = repository("renames") else { return };
        let rename = |from: &str, to: &str| {
            let (from, to) = (root.join(from), root.join(to));
            std::fs::rename(&from, &to).unwrap();
            tell(&root, &from, &to).unwrap();
        };
        let listed = || -> Vec<(String, State, Option<String>)> {
            let of = |file: Listed| {
                let name = file.path.strip_prefix(&root).unwrap().to_string_lossy().into_owned();
                (name, file.state, file.from)
            };
            read(&root).unwrap().listed.into_iter().map(of).collect()
        };
        assert!(run(&root, &[], &["reset", "-q", "--hard"]).unwrap().status.success());
        assert_eq!(listed(), []);
        rename("gone.txt", "é new.txt");
        assert_eq!(listed(), [("é new.txt".to_string(), State::Renamed, Some("gone.txt".to_string()))]);
        // Only other capitals, and then the old name again.
        rename("é new.txt", "Gone.txt");
        assert_eq!(listed(), [("Gone.txt".to_string(), State::Renamed, Some("gone.txt".to_string()))]);
        rename("Gone.txt", "gone.txt");
        assert_eq!(listed(), []);
        // A folder, with a file that Git doesn't know in it.
        std::fs::write(root.join("src/new.txt"), "new\n").unwrap();
        rename("src", "code");
        let files = listed();
        assert!(files.contains(&("code\\a.txt".into(), State::Renamed, Some("src/a.txt".into()))), "{files:?}");
        assert!(files.contains(&("code\\new.txt".into(), State::New, None)), "{files:?}");
        rename("code/new.txt", "code/other.txt");
        assert!(listed().contains(&("code\\other.txt".into(), State::New, None)));
        rename("code", "src");
        assert_eq!(listed(), [("src\\other.txt".to_string(), State::New, None)]);
        // What was ready for the commit under the new name stays.
        std::fs::remove_file(root.join("gone.txt")).unwrap();
        rename("src/a.txt", "gone.txt");
        let files = listed();
        assert!(files.contains(&("gone.txt".into(), State::Changed, None)), "{files:?}");
        assert!(files.contains(&("src\\a.txt".into(), State::Deleted, None)), "{files:?}");
        remove(&root);
    }
}
