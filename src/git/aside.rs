//! Puts changes aside and brings them back, which Git calls a stash.
//!
//! Git stops in the middle if it can't bring back a file, and then some are changed and others aren't. So this looks
//! for everything that could be in the way first, and only starts if there is nothing.
use std::collections::HashSet;
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;

use mdcore::git::{aside_name, files_of_commits, read_asides};
use windows::Win32::Foundation::ERROR_SHARING_VIOLATION;
use windows::Win32::Storage::FileSystem::{DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT};

use super::*;

/// A file that was put aside, and the commit that has its text.
#[derive(Clone, PartialEq)]
pub struct Kept {
    pub file: Listed,
    commit: String,
    /// The commit with the text before.
    base: String,
}

/// The files of everything that was put aside, by the names of their commits.
pub struct Looked {
    pub root: PathBuf,
    pub files: HashMap<String, Vec<Kept>>,
}

/// What was put aside, the last first. Only for a repository that was checked.
pub(super) fn all(root: &Path, common: &Path) -> Vec<Aside> {
    // Git only has to be asked if there can be something, which most repositories don't have.
    let has_some = common.join("logs/refs/stash").is_file() || common.join("reftable").is_dir();
    if !has_some {
        return Vec::new();
    }
    let list = ["log", "-g", "--no-show-signature", "--format=%H%x00%ct%x00%P%x00%gs", "refs/stash", "--"];
    match run(root, &[], &list) {
        Ok(answer) if answer.status.success() => read_asides(&answer.stdout),
        _ => Vec::new(),
    }
}

/// Looks into everything that was put aside, and sends `message` with a `Box<Looked>` in `lparam`.
pub fn look(window: HWND, message: u32, root: PathBuf, asides: Vec<Aside>) {
    let window = window.0 as isize;
    let _ = std::thread::Builder::new().spawn(move || {
        let files = check(&root).and_then(|_| files_of(&root, &asides)).unwrap_or_default();
        send(window, message, Looked { root, files });
    });
}

fn files_of(root: &Path, asides: &[Aside]) -> io::Result<HashMap<String, Vec<Kept>>> {
    // Each with the commit before, and those with new files with nothing.
    let of = |aside: &Aside| match &aside.new {
        Some(new) => format!("{} {}\n{new}\n", aside.id, aside.base),
        None => format!("{} {}\n", aside.id, aside.base),
    };
    let questions: String = asides.iter().map(of).collect();
    let list = ["diff-tree", "--stdin", "--root", "-r", "-z", "--name-status", "--no-renames", "--no-ext-diff"];
    let mut command = asking(root, &[], &list);
    let output = give(&mut command, questions.as_bytes()).map_err(why_not)?;
    if !output.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).into_owned()));
    }
    let mut found = files_of_commits(&output.stdout);
    let mut all = HashMap::new();
    for aside in asides {
        let mut kept = Vec::new();
        for commit in [Some(&aside.id), aside.new.as_ref()].into_iter().flatten() {
            let files = found.remove(commit).unwrap_or_default();
            kept.extend(files.into_iter().filter(|file| is_inside(&file.path)).map(|File { path, state, .. }| Kept {
                file: Listed { path: root.join(path.replace('/', "\\")), state, from: None },
                commit: commit.clone(),
                base: aside.base.clone(),
            }));
        }
        kept.sort_by_cached_key(|kept| in_order(&kept.file.path));
        all.insert(aside.id.clone(), kept);
    }
    Ok(all)
}

/// Reads both texts of a file that was put aside, and sends `message` with a `Box<Texts>` in `lparam`.
pub fn compare(window: HWND, message: u32, number: usize, root: PathBuf, kept: Kept) {
    let window = window.0 as isize;
    let _ = std::thread::Builder::new().spawn(move || {
        let both = match check(&root) {
            Ok(_) => both_texts(&root, &kept),
            Err(_) => Err("This file can't be read now"),
        };
        send(window, message, Texts::new(number, kept.file.path, both));
    });
}

fn both_texts(root: &Path, Kept { file, commit, base }: &Kept) -> Result<Both, &'static str> {
    let Ok(own) = file.path.strip_prefix(root) else { return Err("This file is somewhere else") };
    let own = own.to_string_lossy().replace('\\', "/");
    let text = |commit: &str, is_there: bool| {
        text_of(if is_there { bytes_of(root, commit, &own).unwrap_or_default() } else { Vec::new() })
    };
    let (old, new) = (text(base, file.state != State::New)?, text(commit, file.state != State::Deleted)?);
    let found = changes(&old, &new);
    Ok((old, new, found))
}

// ---- Changing something

/// Puts all changes aside, also new files, and goes to another branch.
pub(super) fn put(root: &Path, branch: &str) -> Result<String, Failed> {
    may_change(root)?;
    let looked = look_into(root).map_err(|error| error.to_string())?;
    is_finished(&looked.folder)?;
    // These are questions that don't need each other, and starting Git takes the time.
    let place = format!("refs/heads/{branch}");
    let (own, can_go, out, hidden) = std::thread::scope(|scope| {
        let can_go = scope.spawn(|| can_go(root, &place));
        let out = scope.spawn(|| all_taken_out(root, "--no-renames"));
        let hidden = scope.spawn(|| hidden(root));
        let failed = "Git can't be asked now.";
        let own = read_now(root);
        let can_go = can_go.join().unwrap_or(Err(failed.into()));
        (own, can_go, out.join().unwrap_or(Err(failed.into())), hidden.join().unwrap_or(Err(failed.into())))
    });
    let own = own?;
    let count = own.listed.len();
    can_go?;
    let (taken, mut out) = (taken_by_files(root, &own.listed), out?);
    out.retain(|name| !taken.contains(name));
    let mut kept = None;
    if count > 0 {
        is_free(root, own.listed.iter().map(|file| file.path.as_path()))?;
        can_be_kept(&own, out, hidden?)?;
        forget_moves(root, &taken)?;
        let result = stash(root, &["push", "--quiet", "--include-untracked", "-m", &aside_name(count)]);
        let now = read_now(root)?;
        kept = now.asides.into_iter().next().filter(|aside| own.asides.first() != Some(aside)).map(|aside| aside.id);
        // Git can also say that it worked while there are still files. Others can be new now: those that a changed
        // `.gitignore` left out.
        let before: HashSet<&PathBuf> = own.listed.iter().map(|file| &file.path).collect();
        let is_left = now.listed.iter().any(|file| before.contains(&file.path));
        if let Err(why) = result.and(if is_left { Err(String::new()) } else { Ok(()) }) {
            let what = if kept.is_some() {
                "Not all files could be cleared away. All changes are in the list “Put aside” too, so nothing is lost."
            } else {
                "Nothing was put aside."
            };
            return Err(format!("{what}\n\n{}", plain_answer(&why)).trim_end().to_string().into());
        }
    }
    if let Err(why) = go_to(root, branch, &["--no-guess", branch]) {
        let back = kept.map_or(Ok(()), |id| bring_back(root, &id, false).map(|_| ()));
        let end = if back.is_err() { "\n\nYour changes are in the list “Put aside”." } else { "" };
        return Err(format!("{}{end}", plain_answer(&why)).into());
    }
    let files = if count == 1 { "1 file".to_string() } else { format!("{count} files") };
    Ok(match count {
        // A file can look changed and be the same.
        _ if kept.is_none() => format!("Now on {branch}"),
        1 => format!("Now on {branch}. {files} of {} is put aside", own.branch),
        _ => format!("Now on {branch}. {files} of {} are put aside", own.branch),
    })
}

/// Brings changes back. They aren't put aside then anymore. Nothing is changed if a file is in the way.
pub(super) fn bring_back(root: &Path, id: &str, is_apart: bool) -> Result<String, Failed> {
    may_change(root)?;
    let looked = look_into(root).map_err(|error| error.to_string())?;
    is_finished(&looked.folder)?;
    let Some(aside) = all(root, &looked.common).into_iter().find(|aside| aside.id == id) else {
        return Err("These changes aren't put aside anymore.".to_string().into());
    };
    let is_all;
    let said = if is_apart {
        let own = read_now(root)?;
        let name = new_branch(root, aside.branch.as_deref())?;
        can_go(root, &aside.base)?;
        go_to(root, &name, &["--create", &name, &aside.base])?;
        let result = apply(root, &aside);
        is_all = result.as_ref().is_ok_and(|is_all| *is_all);
        if let Err(failed) = result {
            if read_now(root).is_ok_and(|now| now.listed == own.listed) {
                // Nothing was changed yet, so there is a way back.
                let commit = own.commit.unwrap_or_default();
                let back = go_to(root, &own.branch, &["--no-guess", &own.branch]).or_else(|_| {
                    let result = command(root, &["switch", "--quiet", "--detach", &commit], &[]);
                    // Also if only a hook failed.
                    if head(root).is_none() { Ok(()) } else { result }
                });
                if back.is_ok() {
                    let _ = command(root, &["branch", "--quiet", "-D", &name], &[]);
                }
            }
            return Err(failed);
        }
        format!("Your changes are back on the new branch {name}")
    } else {
        is_all = apply(root, &aside)?;
        match aside.count {
            Some(1) => "Your file is back".into(),
            Some(count) => format!("Your {count} files are back"),
            None => "The changes are back".into(),
        }
    };
    if !is_all {
        return Ok(format!("{said}, but not what was ready for the commit. That is still put aside"));
    }
    // If this fails, they are there twice, which is better than not at all.
    let _ = forget(root, id);
    Ok(said)
}

/// Forgets changes that were put aside.
pub(super) fn forget(root: &Path, id: &str) -> Result<String, String> {
    let looked = look_into(root).map_err(|error| error.to_string())?;
    // Git only takes a number here, and another program can have put something aside since then.
    let place = all(root, &looked.common).iter().position(|aside| aside.id == id);
    let Some(place) = place else { return Err("These changes aren't put aside anymore.".into()) };
    // The list can leave out something that isn't like the others, and then the numbers after it are larger.
    let name = |place: usize| format!("stash@{{{place}}}");
    let is_it = |place: &usize| {
        let answer = run(root, &[], &["rev-parse", "--verify", "--quiet", &name(*place)]);
        answer.is_ok_and(|answer| String::from_utf8_lossy(&answer.stdout).trim_end() == id)
    };
    let Some(place) = (place..place + 20).find(is_it) else {
        return Err("Git doesn't say which one this is. Nothing was deleted.".into());
    };
    command(root, &["stash", "drop", "--quiet", &name(place)], &[])?;
    Ok("Deleted".into())
}

/// What there is now, for a change.
fn read_now(root: &Path) -> Result<Repository, String> {
    read_as(root, true).map_err(|error| plain_answer(&error.to_string()))
}

/// Git puts these aside without a word, and can't bring them back or writes over them.
fn can_be_kept(own: &Repository, mut out: Vec<String>, hidden: Vec<String>) -> Result<(), String> {
    // One that Git leaves out now is only deleted there, and comes back.
    let seen = own.listed.iter().filter(|file| file.state != State::Deleted);
    let seen: HashSet<String> = seen.map(|file| name_of(&own.root, &file.path)).collect();
    out.retain(|name| seen.contains(name));
    if !out.is_empty() {
        return Err(format!(
            "These files were taken out of Git, but they are still in the folder:\n\n{}\n\nCommit that first. Nothing \
             was changed.",
            out.join("\n")
        ));
    }
    let lost = without_a_place(own)?;
    if !lost.is_empty() {
        return Err(format!(
            "A folder is in the place of a file now, and Git doesn't know these files in it. It couldn't bring them \
             back:\n\n{}\n\nCommit that first. Nothing was changed.",
            lost.join("\n")
        ));
    }
    if !hidden.is_empty() {
        return Err(format!(
            "Git was told not to look at changes in these files (assume-unchanged), and would overwrite them:\n\n{}\n\n\
             Nothing was changed. This makes Git look at one again:\ngit update-index --no-assume-unchanged <file>",
            // Not as a part of the command: a name can have something in it that a command line would run.
            hidden.join("\n")
        ));
    }
    Ok(())
}

/// The files that Git doesn't know in a folder that has the place of one of its files.
fn without_a_place(own: &Repository) -> Result<Vec<String>, String> {
    let of = |state: State| own.listed.iter().filter(move |file| file.state == state);
    let before = own.listed.iter().filter_map(|file| file.was(&own.root));
    let gone = of(State::Deleted).map(|file| file.path.clone()).chain(before);
    let gone: HashSet<String> = gone.map(|path| lower(&path)).collect();
    let is_below = |file: &&Listed| file.path.ancestors().skip(1).any(|folder| gone.contains(&lower(folder)));
    let mut files: Vec<String> = of(State::New).filter(is_below).map(|file| name_of(&own.root, &file.path)).collect();
    if !files.is_empty() {
        let known = known(&own.root)?;
        files.retain(|name| !known.contains(&name.to_lowercase()));
    }
    Ok(files)
}

/// The files that Git knows, in small letters.
fn known(root: &Path) -> Result<HashSet<String>, String> {
    let answer = run(root, &[], &["ls-files", "-z"]).map_err(|error| error.to_string())?;
    Ok(String::from_utf8_lossy(&answer.stdout).split_terminator('\0').map(str::to_lowercase).collect())
}

/// The files with changes that Git was told not to look at.
fn hidden(root: &Path) -> Result<Vec<String>, String> {
    let answer = run(root, &[], &["ls-files", "-v", "-s", "-z"]).map_err(|error| error.to_string())?;
    let answer = String::from_utf8_lossy(&answer.stdout);
    let of = |line: &str| -> Option<(String, String)> {
        let (about, name) = line.split_once('\t')?;
        let mut about = about.split(' ');
        let is_hidden = about.next()? == "h" && about.next()?.starts_with("100") && !name.contains('\n');
        is_hidden.then_some((about.next()?.to_string(), name.to_string()))
    };
    let all: Vec<_> = answer.split_terminator('\0').filter_map(of).filter(|(_, name)| is_there(root, name)).collect();
    if all.is_empty() {
        return Ok(Vec::new());
    }
    // With line ends that Git would change, a file is the same only as it is.
    let changed = other_ones(root, all, &["--stdin-paths"])?;
    let changed = other_ones(root, changed, &["--stdin-paths", "--no-filters"])?;
    Ok(changed.into_iter().map(|(_, name)| name).collect())
}

/// Those of the files that have another content than the one with this name in Git.
fn other_ones(root: &Path, files: Vec<(String, String)>, how: &[&str]) -> Result<Vec<(String, String)>, String> {
    if files.is_empty() {
        return Ok(files);
    }
    let names: String = files.iter().map(|(_, name)| format!("{name}\n")).collect();
    let mut command = plain(root);
    command.arg("hash-object").args(how);
    let now = give(&mut command, names.as_bytes()).map_err(|error| error.to_string())?;
    let now = String::from_utf8_lossy(&now.stdout);
    let mut now = now.lines();
    // Without an answer, it could be another one.
    Ok(files.into_iter().filter(|(before, _)| now.next() != Some(before.as_str())).collect())
}

/// The files in a folder, if all of them are in this list and there is at least one. A link isn't a folder here, as
/// reading it would go to where it leads.
fn only_these(root: &Path, folder: &Path, list: &HashSet<String>) -> Option<Vec<String>> {
    if !folder.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let mut files = Vec::new();
    for entry in folder.read_dir().ok()? {
        let entry = entry.ok()?;
        if entry.file_type().ok()?.is_dir() {
            files.extend(only_these(root, &entry.path(), list)?);
        } else {
            files.push(Some(name_of(root, &entry.path())).filter(|name| list.contains(&name.to_lowercase()))?);
        }
    }
    (!files.is_empty()).then_some(files)
}

/// Its path from the folder of the repository, as Git writes it.
pub(super) fn name_of(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

/// Whether all files can be replaced that are other ones there. Git goes on without those in use, and says that it
/// worked.
pub(super) fn can_go(root: &Path, place: &str) -> Result<(), String> {
    let how = ["diff", "--name-only", "--no-renames", "--no-ext-diff", "--ignore-submodules=all", "-z"];
    let list = [&how[..], &["HEAD", place, "--"]].concat();
    // In a repository without a commit there is nothing to compare. If the place is wrong, Git says so later.
    let Ok(answer) = run(root, &[], &list) else { return Ok(()) };
    let names = String::from_utf8_lossy(&answer.stdout);
    let names = names.split_terminator('\0').filter(|name| is_inside(name));
    let paths: Vec<PathBuf> = names.map(|name| root.join(name.replace('/', "\\"))).collect();
    is_free(root, paths.iter().map(PathBuf::as_path))
}

/// Git writes its index several times for this, and frees it in between. If another program took it then, only some of
/// the files would be back. So this takes it for the whole time, and Git works with a copy.
fn stash(root: &Path, arguments: &[&str]) -> Result<(), String> {
    let folder = look_into(root).map_err(|error| error.to_string())?.folder;
    let [index, copy] = ["index", "index.stryk"].map(|name| folder.join(name));
    // The program doesn't end as long as it is taken.
    let _busy = renames::Busy::new();
    let lock = Lock::take(&folder)?;
    let failed = |error: io::Error| error.to_string();
    // From one that was stopped in the middle. Nobody else uses it, as this one has the lock.
    let _ = std::fs::remove_file(folder.join("index.stryk.lock"));
    std::fs::copy(&index, &copy).map_err(failed)?;
    // Without `GIT_LITERAL_PATHSPECS`, as Git uses a pattern itself to clear away new files.
    let mut command = plain(root);
    command.env_remove("GIT_LITERAL_PATHSPECS").env("GIT_INDEX_FILE", &copy);
    let result = succeed(command, &[&["stash"], arguments].concat(), &[]);
    // Also if it failed, as it can have changed files by then.
    let is_kept = std::fs::read(&copy).and_then(|all| lock.replace(&all, copy.metadata()?.modified()?));
    let _ = std::fs::remove_file(&copy);
    result.and(is_kept.map_err(failed))
}

/// Whether something that was ready for the commit is only there, and in no file.
fn has_own_index(root: &Path, aside: &Aside) -> bool {
    let index = format!("{}^2", aside.id);
    let names = |from: &str, to: &str| -> Option<HashSet<String>> {
        let answer = run(root, &[], &["diff-tree", "-r", "-z", "--name-only", "--no-renames", from, to]).ok()?;
        let text = String::from_utf8_lossy(&answer.stdout);
        answer.status.success().then(|| text.split_terminator('\0').map(str::to_string).collect())
    };
    let both = names(&aside.base, &index).zip(names(&index, &aside.id));
    both.is_none_or(|(ready, other)| !ready.is_disjoint(&other))
}

/// Puts the changes into the files, if nothing is in the way. Returns false if what was ready for the commit doesn't
/// fit and would be lost.
fn apply(root: &Path, aside: &Aside) -> Result<bool, Failed> {
    let failed = |error: io::Error| Failed::from(plain_answer(&error.to_string()));
    let kept = files_of(root, std::slice::from_ref(aside)).map_err(failed)?.remove(&aside.id).unwrap_or_default();
    let now = read_now(root)?;
    let name = |kept: &Kept| name_of(root, &kept.file.path);
    let clash = |clash: Clash, names: Vec<String>| {
        Err(Failed { why: String::new(), clash: Some(clash), files: named(root, names) })
    };
    let moved: HashSet<String> =
        now.listed.iter().filter_map(|file| Some(lower(&root.join(file.from.as_ref()?.replace('/', "\\"))))).collect();
    let has_changes = |kept: &&Kept| {
        let path = lower(&kept.file.path);
        now.files.contains_key(&path) || moved.contains(&path)
    };
    let changed: Vec<String> = kept.iter().filter(has_changes).map(name).collect();
    if !changed.is_empty() {
        return clash(Clash::Now, changed);
    }
    // Other files with the names of new ones: Git either has them in a commit by now, or leaves them out on purpose.
    // A file can also be in the place of a folder that is needed.
    // That one and the files of such a folder can also be deleted together with this, and then they aren't in the way.
    let is_unknown = |kept: &Kept| Some(&kept.commit) == aside.new.as_ref();
    let deleted = kept.iter().filter(|kept| kept.file.state == State::Deleted && !is_unknown(kept));
    let deleted: HashSet<String> = deleted.map(|kept| name(kept).to_lowercase()).collect();
    let in_place = |kept: &Kept| -> Vec<(String, bool)> {
        let is_file = |folder: &&Path| folder.symlink_metadata().is_ok_and(|about| !about.is_dir());
        let folders = kept.file.path.ancestors().skip(1).take_while(|folder| *folder != root);
        // From the outer one on, so that nothing behind a link is looked at.
        if let Some(file) = folders.collect::<Vec<_>>().into_iter().rev().find(is_file) {
            let file = name_of(root, file);
            let is_own = is_unknown(kept) || !deleted.contains(&file.to_lowercase());
            return vec![(file, is_own)];
        }
        if kept.file.path.symlink_metadata().is_err() {
            return Vec::new();
        }
        match only_these(root, &kept.file.path, &deleted) {
            Some(files) => files.into_iter().map(|file| (file, false)).collect(),
            None => vec![(name(kept), is_unknown(kept))],
        }
    };
    let new = kept.iter().filter(|kept| kept.file.state == State::New);
    let mut taken: Vec<(String, bool)> = new.flat_map(in_place).collect();
    taken.sort();
    taken.dedup();
    if !taken.is_empty() {
        let known = known(root)?;
        let (committed, others): (Vec<_>, Vec<_>) =
            taken.into_iter().partition(|(name, _)| known.contains(&name.to_lowercase()));
        if !others.is_empty() {
            return clash(Clash::Now, others.into_iter().map(|(name, _)| name).collect());
        }
        // The others are compared below.
        let committed = committed.into_iter().filter(|(_, is_own)| *is_own);
        let committed: Vec<String> = committed.map(|(name, _)| name).collect();
        if !committed.is_empty() {
            return clash(Clash::Commits, committed);
        }
    }
    if now.commit.as_ref() != Some(&aside.base) {
        let base = format!("--merge-base={}", aside.base);
        let list = ["merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", &base, "HEAD", &aside.id];
        let answer = plain(root).env("LC_ALL", "C").args(list).stdin(Stdio::null()).output();
        let answer = answer.map_err(|error| failed(why_not(error)))?;
        match answer.status.code() {
            Some(0) => {}
            Some(1) => {
                let text = String::from_utf8_lossy(&answer.stdout);
                // The first one is the name of what came out of it.
                let files = text.split('\0').skip(1).take_while(|name| !name.is_empty()).map(str::to_string);
                return clash(Clash::Commits, files.collect());
            }
            _ => return Err(plain_answer(&String::from_utf8_lossy(&answer.stderr)).into()),
        }
    }
    is_free(root, kept.iter().map(|kept| kept.file.path.as_path()))?;
    let result = match stash(root, &["apply", "--quiet", "--index", &aside.id]) {
        Ok(()) => Ok(true),
        // What was ready for the commit doesn't fit anymore, and the files do. Nothing was changed yet.
        Err(why) if why.contains("Try without --index") => {
            stash(root, &["apply", "--quiet", "--no-index", &aside.id]).map(|()| !has_own_index(root, aside))
        }
        Err(why) => Err(why),
    };
    result.map_err(|why| {
        let is_same = read_now(root).is_ok_and(|after| after.listed == now.listed);
        let what = match is_same {
            true => "Nothing was changed.",
            false => "Some files can be back and others not. All of them are still put aside.",
        };
        format!("{what}\n\n{}", plain_answer(&why)).into()
    })
}

/// Git has to forget that something isn't finished when it puts changes aside.
pub(super) fn is_finished(folder: &Path) -> Result<(), String> {
    let all = ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-merge", "rebase-apply"];
    match all.iter().any(|name| folder.join(name).symlink_metadata().is_ok()) {
        true => Err("Something isn't finished here, such as a merge. Finish it with the command line first.".into()),
        false => Ok(()),
    }
}

/// Whether the files can be replaced. Another program can have one in use, and then Git would stop in the middle.
fn is_free<'a>(root: &Path, files: impl Iterator<Item = &'a Path>) -> Result<(), String> {
    // Nothing behind a link is opened, as it could lead to another computer. Git doesn't follow one here either.
    for path in files.filter(|path| path.parent().is_some_and(|folder| is_real(root, folder))) {
        // All others may read, write and delete it meanwhile. A link is opened itself.
        let flags = FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0;
        let result = OpenOptions::new().access_mode(DELETE.0).share_mode(7).custom_flags(flags).open(path);
        if result.is_err_and(|error| error.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32)) {
            let name = path.strip_prefix(root).unwrap_or(path).display();
            return Err(format!("{name} is in use by another program. Nothing was changed."));
        }
    }
    Ok(())
}

/// A name that no branch has.
fn new_branch(root: &Path, from: Option<&str>) -> Result<String, String> {
    let answer = run(root, &[], &["for-each-ref", "--format=%(refname:lstrip=2)", "refs/heads"]);
    let answer = answer.map_err(|error| error.to_string())?;
    let all: HashSet<String> = String::from_utf8_lossy(&answer.stdout).lines().map(str::to_lowercase).collect();
    let name = format!("{}-put-aside", from.filter(|name| !name.starts_with('-')).unwrap_or("changes"));
    let others = (2..).map(|number| format!("{name}-{number}"));
    let is_new = |name: &String| !all.contains(&name.to_lowercase());
    std::iter::once(name.clone()).chain(others).find(is_new).ok_or_else(String::new)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{remove, repository};
    use super::*;

    /// A repository with a second branch `other`, where `src/a.txt` is another one.
    fn with_branches(name: &str) -> Option<PathBuf> {
        let root = repository(name)?;
        git(&root, &["config", "user.name", "Test"]);
        git(&root, &["config", "user.email", "test@example.com"]);
        git(&root, &["switch", "-q", "-c", "other"]);
        write(&root, "src/a.txt", "one\nother\n");
        git(&root, &["commit", "-q", "-a", "-m", "Other"]);
        git(&root, &["switch", "-q", "main"]);
        Some(root)
    }

    fn git(root: &Path, arguments: &[&str]) -> String {
        let answer = run(root, &[], arguments).unwrap();
        assert!(answer.status.success(), "{arguments:?}: {}", String::from_utf8_lossy(&answer.stderr));
        String::from_utf8_lossy(&answer.stdout).trim_end().to_string()
    }

    fn write(root: &Path, name: &str, text: &str) {
        std::fs::write(root.join(name), text).unwrap();
    }

    fn text(root: &Path, name: &str) -> Option<String> {
        std::fs::read_to_string(root.join(name)).ok()
    }

    fn status(root: &Path) -> String {
        git(root, &["status", "--porcelain", "--untracked-files=all"])
    }

    /// Changes of each kind.
    fn change(root: &Path) {
        write(root, "src/a.txt", "one\nmine\n");
        write(root, "new é.txt", "new\n");
        write(root, "staged.txt", "staged\n");
        git(root, &["add", "staged.txt"]);
        std::fs::remove_file(root.join("gone.txt")).unwrap();
    }

    fn names(failed: &Failed) -> Vec<&str> {
        failed.files.iter().map(|file| file.name.as_str()).collect()
    }

    #[test]
    fn all_changes_are_put_aside_and_come_back() {
        let Some(root) = with_branches("aside") else { return };
        assert_eq!(read(&root).unwrap().asides, []);
        change(&root);
        write(&root, ".git/info/exclude", "left.txt\n");
        write(&root, "left.txt", "left out\n");
        // One in it that has its own, which is nothing of this one.
        std::fs::create_dir(root.join("inner")).unwrap();
        git(&root.join("inner"), &["init", "-q"]);
        write(&root, "inner/own.txt", "own\n");
        let before = status(&root);

        assert_eq!(put(&root, "other").unwrap(), "Now on other. 4 files of main are put aside");
        let there = read(&root).unwrap();
        assert_eq!((there.branch.as_str(), there.listed.len()), ("other", 0));
        assert_eq!(text(&root, "src/a.txt").unwrap(), "one\nother\n");
        assert_eq!((text(&root, "new é.txt"), text(&root, "staged.txt")), (None, None));
        assert_eq!((text(&root, "left.txt").unwrap(), text(&root, "inner/own.txt").unwrap()).1, "own\n");
        let [aside] = &there.asides[..] else { panic!("{:?}", there.asides) };
        assert_eq!((aside.branch.as_deref(), aside.count, aside.name.as_deref()), (Some("main"), Some(4), None));

        let kept = files_of(&root, &there.asides).unwrap().remove(&aside.id).unwrap();
        let of = |kept: &Kept| (kept.file.path.strip_prefix(&root).unwrap().to_path_buf(), kept.file.state);
        let expected = [
            ("gone.txt", State::Deleted), ("new é.txt", State::New), ("staged.txt", State::New),
            ("src\\a.txt", State::Changed),
        ];
        assert_eq!(kept.iter().map(of).collect::<Vec<_>>(), expected.map(|(name, state)| (PathBuf::from(name), state)));
        let texts = |index: usize| both_texts(&root, &kept[index]).map(|(old, new, _)| [old, new]).unwrap();
        assert_eq!(texts(0).each_ref().map(|text| &**text), ["x\n", ""]);
        assert_eq!(texts(1).each_ref().map(|text| &**text), ["", "new\n"]);
        assert_eq!(texts(3).each_ref().map(|text| &**text), ["one\ntwo\n", "one\nmine\n"]);

        git(&root, &["switch", "-q", "main"]);
        assert_eq!(bring_back(&root, &aside.id, false).unwrap(), "Your 4 files are back");
        assert_eq!(status(&root), before);
        assert_eq!((text(&root, "src/a.txt").unwrap().as_str(), text(&root, "gone.txt")), ("one\nmine\n", None));
        assert_eq!(read(&root).unwrap().asides, []);
        assert_eq!(bring_back(&root, &aside.id, false).unwrap_err().why, "These changes aren't put aside anymore.");
        remove(&root);
    }

    #[test]
    fn nothing_is_changed_if_they_cannot_come_back() {
        let Some(root) = with_branches("aside-clash") else { return };
        change(&root);
        put(&root, "other").unwrap();
        let id = read(&root).unwrap().asides[0].id.clone();
        // `other` has another line in the same place.
        let failed = bring_back(&root, &id, false).unwrap_err();
        assert_eq!((failed.clash, names(&failed)), (Some(Clash::Commits), vec!["src\\a.txt"]));
        assert_eq!((status(&root), text(&root, "new é.txt")), (String::new(), None));

        // A file with the name of a new one, and one that has changes now.
        git(&root, &["switch", "-q", "main"]);
        write(&root, "new é.txt", "another\n");
        write(&root, "src/a.txt", "now\n");
        let failed = bring_back(&root, &id, false).unwrap_err();
        assert_eq!((failed.clash, names(&failed)), (Some(Clash::Now), vec!["new é.txt", "src\\a.txt"]));
        // Also if Git leaves that file out.
        git(&root, &["checkout", "-q", "src/a.txt"]);
        write(&root, ".git/info/exclude", "new*\n");
        let failed = bring_back(&root, &id, false).unwrap_err();
        assert_eq!((failed.clash, names(&failed)), (Some(Clash::Now), vec!["new é.txt"]));
        // Or if somebody committed it since then.
        git(&root, &["add", "-f", "new é.txt"]);
        git(&root, &["commit", "-q", "-m", "Another"]);
        let failed = bring_back(&root, &id, false).unwrap_err();
        assert_eq!((failed.clash, names(&failed)), (Some(Clash::Commits), vec!["new é.txt"]));
        assert_eq!((status(&root), text(&root, "new é.txt").unwrap()), (String::new(), "another\n".into()));
        assert_eq!(text(&root, "src/a.txt").unwrap(), "one\ntwo\n");
        assert_eq!(read(&root).unwrap().asides.len(), 1);

        // On a new branch, they are as they were.
        write(&root, ".git/info/exclude", "");
        let said = bring_back(&root, &id, true).unwrap();
        assert_eq!(said, "Your changes are back on the new branch main-put-aside");
        assert_eq!((text(&root, "new é.txt").unwrap(), text(&root, "src/a.txt").unwrap().as_str()).1, "one\nmine\n");
        assert_eq!(text(&root, "new é.txt").unwrap(), "new\n");
        let there = read(&root).unwrap();
        assert_eq!((there.branch.as_str(), there.listed.len(), there.asides.len()), ("main-put-aside", 4, 0));
        remove(&root);
    }

    #[test]
    fn a_new_branch_goes_away_again_if_a_file_is_in_the_way_there_too() {
        let Some(root) = with_branches("aside-apart") else { return };
        write(&root, "new.txt", "new\n");
        put(&root, "other").unwrap();
        write(&root, "new.txt", "another\n");
        let id = read(&root).unwrap().asides[0].id.clone();
        git(&root, &["branch", "main-put-aside"]);
        let failed = bring_back(&root, &id, true).unwrap_err();
        assert_eq!((failed.clash, names(&failed)), (Some(Clash::Now), vec!["new.txt"]));
        let branches = git(&root, &["branch", "--format=%(refname:short)"]);
        assert_eq!(branches.lines().collect::<Vec<_>>(), ["main", "main-put-aside", "other"]);
        let there = read(&root).unwrap();
        assert_eq!((there.branch.as_str(), there.asides.len()), ("other", 1));
        assert_eq!(text(&root, "new.txt").unwrap(), "another\n");

        // The same if another program has a file in use.
        std::fs::remove_file(root.join("new.txt")).unwrap();
        git(&root, &["switch", "-q", "main"]);
        std::fs::remove_file(root.join("gone.txt")).unwrap();
        put(&root, "other").unwrap();
        git(&root, &["switch", "-q", "main"]);
        let id = read(&root).unwrap().asides[0].id.clone();
        let busy = OpenOptions::new().read(true).share_mode(1).open(root.join("gone.txt")).unwrap();
        let failed = bring_back(&root, &id, true).unwrap_err();
        assert_eq!(failed.why, "gone.txt is in use by another program. Nothing was changed.");
        drop(busy);
        assert_eq!(git(&root, &["branch", "--format=%(refname:short)"]), branches);
        let there = read(&root).unwrap();
        assert_eq!((there.branch.as_str(), there.listed.len(), there.asides.len()), ("main", 0, 2));
        remove(&root);
    }

    #[test]
    fn a_file_in_use_stops_it_before_anything_is_changed() {
        let Some(root) = with_branches("aside-busy") else { return };
        change(&root);
        let before = status(&root);
        // It can be read, but not deleted.
        let busy = OpenOptions::new().read(true).share_mode(1).open(root.join("new é.txt")).unwrap();
        let failed = put(&root, "other").unwrap_err();
        assert_eq!(failed.why, "new é.txt is in use by another program. Nothing was changed.");
        assert_eq!((status(&root), read(&root).unwrap().asides.len()), (before.clone(), 0));
        drop(busy);
        // A branch that isn't there: all changes are where they were.
        let failed = put(&root, "nowhere").unwrap_err();
        assert!(failed.why.contains("nowhere") && !failed.why.contains("Put aside"), "{}", failed.why);
        assert_eq!((status(&root), read(&root).unwrap().asides.len()), (before.clone(), 0));
        // While a merge isn't finished, Git would forget about that.
        write(&root, ".git/MERGE_HEAD", "");
        assert!(put(&root, "other").unwrap_err().why.contains("isn't finished"));
        std::fs::remove_file(root.join(".git/MERGE_HEAD")).unwrap();
        assert_eq!(status(&root), before);
        remove(&root);
    }

    #[test]
    fn nothing_that_was_ready_for_the_commit_gets_lost() {
        let Some(root) = with_branches("aside-index") else { return };
        write(&root, "src/a.txt", "one\nstaged\n");
        git(&root, &["add", "src/a.txt"]);
        write(&root, "src/a.txt", "one\ntwo\n\n\n\nend\n");
        write(&root, "gone.txt", "x\ny\n");
        put(&root, "other").unwrap();
        git(&root, &["switch", "-q", "main"]);
        let id = read(&root).unwrap().asides[0].id.clone();
        // What was ready doesn't fit to this one, and the file does.
        write(&root, "src/a.txt", "ONE\ntwo\n");
        git(&root, &["commit", "-q", "-a", "-m", "Near"]);
        match bring_back(&root, &id, false) {
            Ok(said) => {
                assert!(said.contains("ready for the commit"), "{said}");
                assert_eq!(text(&root, "gone.txt").unwrap(), "x\ny\n");
            }
            Err(failed) => assert_eq!(failed.clash, Some(Clash::Commits)),
        }
        assert_eq!(read(&root).unwrap().asides.len(), 1);

        // The same with the file as it was before, so that only the one for the commit is another one.
        git(&root, &["stash", "clear"]);
        git(&root, &["reset", "-q", "--hard"]);
        write(&root, "src/a.txt", "ONE\nstaged\n");
        git(&root, &["add", "src/a.txt"]);
        write(&root, "src/a.txt", "ONE\ntwo\n");
        put(&root, "other").unwrap();
        git(&root, &["switch", "-q", "main"]);
        write(&root, "src/a.txt", "ONE\nmore\n");
        git(&root, &["commit", "-q", "-a", "-m", "More"]);
        let id = read(&root).unwrap().asides[0].id.clone();
        let _ = bring_back(&root, &id, false);
        assert_eq!(read(&root).unwrap().asides.len(), 1);
        remove(&root);
    }

    #[test]
    fn what_could_not_come_back_is_not_put_aside() {
        let Some(root) = with_branches("aside-hidden") else { return };
        // Taken out of Git, and still there.
        git(&root, &["rm", "-q", "--cached", "gone.txt"]);
        let before = status(&root);
        let failed = put(&root, "other").unwrap_err();
        assert!(failed.why.contains("gone.txt") && failed.why.contains("taken out of Git"), "{}", failed.why);
        assert_eq!((status(&root), read(&root).unwrap().asides.len()), (before, 0));
        git(&root, &["reset", "-q", "--hard"]);
        // Git was told not to look at it, and would write over it.
        write(&root, "new.txt", "new\n");
        git(&root, &["update-index", "--assume-unchanged", "gone.txt"]);
        write(&root, "gone.txt", "mine\n");
        let failed = put(&root, "other").unwrap_err();
        assert!(failed.why.contains("gone.txt"), "{}", failed.why);
        assert_eq!((text(&root, "gone.txt").unwrap().as_str(), text(&root, "new.txt").unwrap()).0, "mine\n");
        // Without changes in it, that is no trouble.
        write(&root, "gone.txt", "x\n");
        assert_eq!(put(&root, "other").unwrap(), "Now on other. 1 file of main is put aside");
        remove(&root);
    }

    #[test]
    fn files_that_were_left_out_only_by_a_change_can_stay() {
        let Some(root) = with_branches("aside-ignored") else { return };
        write(&root, ".gitignore", "build/\n");
        std::fs::create_dir(root.join("build")).unwrap();
        write(&root, "build/out.txt", "made\n");
        assert_eq!(put(&root, "other").unwrap(), "Now on other. 1 file of main is put aside");
        assert_eq!((text(&root, "build/out.txt").unwrap(), text(&root, ".gitignore")), ("made\n".into(), None));
        git(&root, &["switch", "-q", "main"]);
        let id = read(&root).unwrap().asides[0].id.clone();
        assert_eq!(bring_back(&root, &id, false).unwrap(), "Your file is back");
        remove(&root);
    }

    #[test]
    fn a_hook_that_fails_does_not_undo_the_switch() {
        let Some(root) = with_branches("aside-hook") else { return };
        std::fs::create_dir_all(root.join(".git/hooks")).unwrap();
        write(&root, ".git/hooks/post-checkout", "#!/bin/sh\nexit 1\n");
        write(&root, "new.txt", "new\n");
        assert_eq!(put(&root, "other").unwrap(), "Now on other. 1 file of main is put aside");
        let there = read(&root).unwrap();
        assert_eq!((there.branch.as_str(), there.listed.len(), there.asides.len()), ("other", 0, 1));
        let said = bring_back(&root, &there.asides[0].id, true).unwrap();
        assert_eq!(said, "Your changes are back on the new branch main-put-aside");
        assert_eq!(text(&root, "new.txt").unwrap(), "new\n");
        work(&root, &Action::Switch("main".into())).unwrap();
        work(&root, &Action::Create("third".into())).unwrap();
        // This one is there already, and one is on it.
        assert!(work(&root, &Action::Create("third".into())).is_err());
        remove(&root);
    }

    #[test]
    fn a_file_in_the_place_of_a_folder_is_in_the_way() {
        let Some(root) = with_branches("aside-folder") else { return };
        std::fs::create_dir(root.join("docs")).unwrap();
        write(&root, "docs/x.txt", "x\n");
        write(&root, "gone.txt", "x\ny\n");
        put(&root, "other").unwrap();
        let _ = std::fs::remove_dir(root.join("docs"));
        write(&root, ".git/info/exclude", "docs\n");
        write(&root, "docs", "a file\n");
        let id = read(&root).unwrap().asides[0].id.clone();
        let failed = bring_back(&root, &id, false).unwrap_err();
        assert_eq!((failed.clash, names(&failed)), (Some(Clash::Now), vec!["docs"]));
        let left = ["docs", "gone.txt"].map(|name| text(&root, name).unwrap());
        assert_eq!(left, ["a file\n", "x\n"]);
        // The same if it is in a commit by now.
        git(&root, &["add", "-f", "docs"]);
        git(&root, &["commit", "-q", "-m", "Docs"]);
        let failed = bring_back(&root, &id, false).unwrap_err();
        assert_eq!((failed.clash, names(&failed)), (Some(Clash::Commits), vec!["docs"]));
        assert_eq!(text(&root, "gone.txt").unwrap(), "x\n");
        remove(&root);
    }

    #[test]
    fn a_file_in_use_that_the_other_branch_changes_stops_it_too() {
        let Some(root) = with_branches("aside-other") else { return };
        write(&root, "new.txt", "new\n");
        let busy = OpenOptions::new().read(true).share_mode(1).open(root.join("src/a.txt")).unwrap();
        let failed = put(&root, "other").unwrap_err();
        assert_eq!(failed.why, "src\\a.txt is in use by another program. Nothing was changed.");
        assert!(work(&root, &Action::Switch("other".into())).unwrap_err().contains("in use"));
        drop(busy);
        let there = read(&root).unwrap();
        assert_eq!((there.branch.as_str(), there.listed.len(), there.asides.len()), ("main", 1, 0));
        remove(&root);
    }

    #[test]
    fn a_hook_that_fails_does_not_stop_the_way_back() {
        let Some(root) = with_branches("aside-hook-back") else { return };
        write(&root, "new.txt", "new\n");
        put(&root, "other").unwrap();
        write(&root, ".git/info/exclude", "new.txt\n");
        write(&root, "new.txt", "mine\n");
        std::fs::create_dir_all(root.join(".git/hooks")).unwrap();
        write(&root, ".git/hooks/post-checkout", "#!/bin/sh\nexit 1\n");
        let id = read(&root).unwrap().asides[0].id.clone();
        let branches = || git(&root, &["for-each-ref", "--format=%(refname:short)", "refs/heads"]);
        let failed = bring_back(&root, &id, true).unwrap_err();
        assert_eq!((failed.clash, names(&failed)), (Some(Clash::Now), vec!["new.txt"]));
        assert_eq!((read(&root).unwrap().branch.as_str(), branches().as_str()), ("other", "main\nother"));
        // The same without a branch.
        git(&root, &["-c", "core.hooksPath=NUL", "switch", "-q", "--detach", "main"]);
        let before = status(&root);
        bring_back(&root, &id, true).unwrap_err();
        assert_eq!((status(&root), branches().as_str()), (before, "main\nother"));
        // A tag can have the name of a branch.
        git(&root, &["tag", "other"]);
        work(&root, &Action::Switch("other".into())).unwrap();
        remove(&root);
    }

    #[test]
    fn a_renamed_file_leaves_its_place() {
        let Some(root) = with_branches("aside-old-name") else { return };
        // Another file has the old name.
        git(&root, &["mv", "gone.txt", "b.txt"]);
        write(&root, "gone.txt", "another one\n");
        put(&root, "other").unwrap();
        work(&root, &Action::Switch("main".into())).unwrap();
        let id = read(&root).unwrap().asides[0].id.clone();
        bring_back(&root, &id, false).unwrap();
        let texts = ["gone.txt", "b.txt"].map(|name| text(&root, name).unwrap());
        assert_eq!(texts, ["another one\n", "x\n"]);
        git(&root, &["reset", "-q", "--hard"]);
        // Now a folder has it, with a file that Git doesn't know.
        git(&root, &["mv", "gone.txt", "b.txt"]);
        std::fs::create_dir(root.join("gone.txt")).unwrap();
        write(&root, "gone.txt/x.txt", "x\n");
        let before = status(&root);
        let failed = put(&root, "other").unwrap_err();
        assert!(failed.why.contains("gone.txt/x.txt"), "{}", failed.why);
        assert_eq!((status(&root), read(&root).unwrap().asides.len()), (before, 0));
        // The same with other capitals, also if the file was only deleted.
        std::fs::rename(root.join("gone.txt"), root.join("GONE.txt")).unwrap();
        assert!(put(&root, "other").unwrap_err().why.contains("GONE.txt/x.txt"));
        git(&root, &["restore", "--staged", "."]);
        std::fs::remove_file(root.join("b.txt")).unwrap();
        assert!(put(&root, "other").unwrap_err().why.contains("GONE.txt/x.txt"));
        remove(&root);
    }

    #[test]
    fn no_other_program_comes_in_between() {
        let Some(root) = with_branches("aside-between") else { return };
        change(&root);
        let before = status(&root);
        put(&root, "other").unwrap();
        work(&root, &Action::Switch("main".into())).unwrap();
        let id = read(&root).unwrap().asides[0].id.clone();
        // Another one begins as soon as Git has written its list the first time.
        write(&root, ".git/hooks/post-index-change", "#!/bin/sh\nset -C\n: > .git/index.lock\n");
        bring_back(&root, &id, false).unwrap();
        assert_eq!(status(&root), before);
        let own: Vec<_> = std::fs::read_dir(root.join(".git")).unwrap().map(|one| one.unwrap().file_name()).collect();
        assert!(!own.iter().any(|name| name.to_string_lossy().starts_with("index.")), "{own:?}");
        remove(&root);
    }

    #[test]
    fn two_files_with_new_names_are_put_aside() {
        let Some(root) = with_branches("aside-two") else { return };
        write(&root, "b.txt", "1\n2\n3\n4\n");
        git(&root, &["add", "b.txt"]);
        git(&root, &["commit", "-q", "-m", "More"]);
        git(&root, &["mv", "gone.txt", "c.txt"]);
        git(&root, &["mv", "b.txt", "Gone.txt"]);
        put(&root, "other").unwrap();
        work(&root, &Action::Switch("main".into())).unwrap();
        let id = read(&root).unwrap().asides[0].id.clone();
        bring_back(&root, &id, false).unwrap();
        let texts = ["Gone.txt", "c.txt"].map(|name| text(&root, name).unwrap());
        assert_eq!(texts, ["1\n2\n3\n4\n", "x\n"]);
        let known = run(&root, &[], &["ls-files"]).unwrap().stdout;
        assert_eq!(String::from_utf8(known).unwrap().to_lowercase().matches("gone.txt").count(), 1);
        remove(&root);
    }

    #[test]
    fn a_folder_can_take_the_place_of_a_file() {
        let Some(root) = with_branches("aside-places") else { return };
        let there_and_back = || {
            let before = status(&root);
            put(&root, "other").unwrap();
            work(&root, &Action::Switch("main".into())).unwrap();
            let id = read(&root).unwrap().asides[0].id.clone();
            bring_back(&root, &id, false).unwrap();
            assert_eq!((status(&root), read(&root).unwrap().asides.len()), (before, 0));
        };
        std::fs::remove_file(root.join("gone.txt")).unwrap();
        std::fs::create_dir(root.join("gone.txt")).unwrap();
        write(&root, "gone.txt/x.txt", "x\n");
        // Git can't bring these back as long as it doesn't know the new one.
        let before = status(&root);
        let failed = put(&root, "other").unwrap_err();
        assert!(failed.why.contains("gone.txt/x.txt"), "{}", failed.why);
        assert_eq!((status(&root), read(&root).unwrap().asides.len()), (before, 0));
        git(&root, &["add", "-A"]);
        there_and_back();
        assert_eq!(text(&root, "gone.txt/x.txt").unwrap(), "x\n");
        // And a file in the place of a folder.
        git(&root, &["commit", "-q", "-m", "Folder"]);
        std::fs::remove_file(root.join("gone.txt/x.txt")).unwrap();
        std::fs::remove_dir(root.join("gone.txt")).unwrap();
        write(&root, "gone.txt", "a file\n");
        there_and_back();
        assert_eq!(text(&root, "gone.txt").unwrap(), "a file\n");
        // But not if there is more in the folder.
        put(&root, "other").unwrap();
        work(&root, &Action::Switch("main".into())).unwrap();
        write(&root, ".git/info/exclude", "own.txt\n");
        write(&root, "gone.txt/own.txt", "mine\n");
        let id = read(&root).unwrap().asides[0].id.clone();
        let failed = bring_back(&root, &id, false).unwrap_err();
        assert_eq!((failed.clash, names(&failed)), (Some(Clash::Now), vec!["gone.txt"]));
        assert_eq!(text(&root, "gone.txt/own.txt").unwrap(), "mine\n");
        remove(&root);
    }

    #[test]
    fn a_file_that_was_taken_out_of_git_is_seen() {
        let Some(root) = with_branches("aside-renamed") else { return };
        git(&root, &["rm", "-q", "--cached", "gone.txt"]);
        let failed = put(&root, "other").unwrap_err();
        assert!(failed.why.contains("gone.txt") && failed.why.contains("taken out of Git"), "{}", failed.why);
        git(&root, &["reset", "-q", "--hard"]);
        // Only other capitals are no trouble.
        git(&root, &["mv", "gone.txt", "moved.txt"]);
        git(&root, &["mv", "moved.txt", "Gone.txt"]);
        put(&root, "other").unwrap();
        remove(&root);
    }

    #[test]
    fn line_ends_are_no_changes() {
        let Some(root) = with_branches("aside-ends") else { return };
        write(&root, "gone.txt", "x\r\n");
        git(&root, &["commit", "-q", "-a", "-m", "Ends"]);
        git(&root, &["config", "core.autocrlf", "true"]);
        git(&root, &["update-index", "--assume-unchanged", "gone.txt"]);
        assert_eq!(hidden(&root), Ok(Vec::new()));
        write(&root, "gone.txt", "y\r\n");
        assert_eq!(hidden(&root), Ok(vec!["gone.txt".to_string()]));
        remove(&root);
    }

    #[test]
    fn nothing_behind_a_link_is_opened() {
        let Some(root) = with_branches("aside-link") else { return };
        let place = root.with_extension("place");
        std::fs::create_dir_all(place.join("deep")).unwrap();
        std::fs::write(place.join("deep/a.txt"), "a\n").unwrap();
        let link = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(root.join("led")).arg(&place).output().unwrap();
        assert!(link.status.success());
        // It would be in use, if somebody looked. The link could lead to another computer.
        let busy = OpenOptions::new().read(true).share_mode(1).open(place.join("deep/a.txt")).unwrap();
        let path = root.join("led").join("deep").join("a.txt");
        assert_eq!(is_free(&root, [path.as_path()].into_iter()), Ok(()));
        assert_eq!(count_lines(&root, &path), None);
        let list = HashSet::from(["led/deep/a.txt".to_string(), "src/a.txt".into()]);
        assert_eq!(only_these(&root, &root.join("led"), &list), None);
        assert_eq!(only_these(&root, &root.join("src"), &list), Some(vec!["src/a.txt".to_string()]));
        drop(busy);
        std::fs::remove_dir(root.join("led")).unwrap();
        std::fs::remove_dir_all(&place).unwrap();
        remove(&root);
    }

    #[test]
    fn only_the_right_one_is_deleted() {
        let Some(root) = with_branches("aside-number") else { return };
        for name in ["older", "mine"] {
            write(&root, "src/a.txt", name);
            git(&root, &["stash", "push", "-q", "-m", name]);
        }
        // Something between them that isn't like one of Git, which the list leaves out.
        let tree = git(&root, &["rev-parse", "HEAD^{tree}"]);
        let who = ["user.name=Test".to_string(), "user.email=test@example.com".into()];
        let odd = run(&root, &who, &["commit-tree", &tree, "-m", "odd"]).unwrap().stdout;
        let odd = String::from_utf8_lossy(&odd).trim().to_string();
        git(&root, &["update-ref", "--create-reflog", "-m", "odd", "refs/stash", &odd]);
        let all = read(&root).unwrap().asides;
        let older = all.iter().find(|aside| aside.name.as_deref() == Some("older")).unwrap();
        forget(&root, &older.id).unwrap();
        let left: Vec<_> = read(&root).unwrap().asides.into_iter().filter_map(|aside| aside.name).collect();
        assert_eq!(left, ["mine"]);
        remove(&root);
    }

    #[test]
    fn what_others_put_aside_is_there_too() {
        let Some(root) = with_branches("aside-others") else { return };
        write(&root, "src/a.txt", "draft\n");
        git(&root, &["stash", "push", "-q", "-m", "a draft"]);
        write(&root, "src/a.txt", "second\n");
        git(&root, &["stash", "push", "-q"]);
        let all = read(&root).unwrap().asides;
        let of = |aside: &Aside| (aside.branch.clone().unwrap(), aside.name.clone(), aside.count);
        assert_eq!(all.iter().map(of).collect::<Vec<_>>(), [
            ("main".to_string(), None, None),
            ("main".into(), Some("a draft".into()), None)
        ]);
        // The other one stays.
        assert_eq!(forget(&root, &all[1].id).unwrap(), "Deleted");
        assert_eq!(read(&root).unwrap().asides, all[..1]);
        assert_eq!(bring_back(&root, &all[0].id, false).unwrap(), "The changes are back");
        assert_eq!(text(&root, "src/a.txt").unwrap(), "second\n");
        remove(&root);
    }

    #[test]
    fn what_was_ready_for_the_commit_does_not_have_to_fit() {
        let Some(root) = with_branches("aside-ready") else { return };
        write(&root, "staged.txt", "same\n");
        git(&root, &["add", "staged.txt"]);
        write(&root, "gone.txt", "x\ny\n");
        put(&root, "other").unwrap();
        // The same file is in a commit by now.
        write(&root, "staged.txt", "same\n");
        git(&root, &["add", "staged.txt"]);
        git(&root, &["commit", "-q", "-m", "Same"]);
        let id = read(&root).unwrap().asides[0].id.clone();
        assert_eq!(bring_back(&root, &id, false).unwrap(), "Your 2 files are back");
        assert_eq!((status(&root).trim(), text(&root, "gone.txt").unwrap().as_str()), ("M gone.txt", "x\ny\n"));
        remove(&root);
    }
}
