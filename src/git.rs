//! Asks Git what changed since the last commit, on a thread of its own. It uses the Git that is installed. Without one,
//! there is nothing to show.
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime};

use mdcore::changes::{Change, changes};
use mdcore::git::{Aside, File, State, Status, filters, hooks, in_the_way, is_elsewhere, is_safe, plain_answer};
use mdcore::languages::Kind;
use mdcore::text;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::code_colours::styles_of;
use crate::folder::{is_online, send};
use crate::message;

pub mod aside;
pub mod branches;
pub mod renames;

/// Larger files are no text that anyone compares.
const LARGEST: usize = 20 << 20;

/// What to ask.
pub struct Request {
    /// The folder that the explorer shows.
    pub folder: Option<PathBuf>,
    /// The file in use, and the commit that its text before is known of.
    pub file: Option<PathBuf>,
    pub known: Option<String>,
    /// The folders with repositories that somebody said yes to, in small letters. Nothing is read in any other.
    pub trusted: Vec<String>,
}

/// A folder with a repository.
#[derive(PartialEq)]
pub struct Repository {
    pub root: PathBuf,
    pub branch: String,
    pub commit: Option<String>,
    /// The files that changed, in the order of their folders.
    pub listed: Vec<Listed>,
    /// The same by their whole paths in small letters, and the folders that they are in.
    pub files: HashMap<String, State>,
    pub folders: HashMap<String, ()>,
    /// What was put aside, the last first.
    pub asides: Vec<Aside>,
}

/// A file that changed.
#[derive(Clone, PartialEq)]
pub struct Listed {
    pub path: PathBuf,
    pub state: State,
    /// Its place in the last commit, from the folder of the repository, if that was another one.
    pub from: Option<String>,
}

impl Listed {
    /// Its place in the last commit, if that was another one.
    pub fn was(&self, root: &Path) -> Option<PathBuf> {
        self.from.as_ref().map(|from| root.join(from.replace('/', "\\")))
    }

    /// Whether it is or was one of these, which are in small letters.
    pub fn is_one_of(&self, root: &Path, paths: &HashSet<String>) -> bool {
        let was = self.was(root).filter(|_| self.state == State::Renamed);
        paths.contains(&lower(&self.path)) || was.is_some_and(|path| paths.contains(&lower(&path)))
    }

    /// The place where it was, if there is another file now. With only other capitals, it is the same file.
    pub fn taken_place(&self, root: &Path) -> Option<&String> {
        let is_other = lower(&self.was(root)?) != lower(&self.path);
        self.from.as_ref().filter(|from| is_other && is_there(root, from))
    }
}

/// The places where renamed files were, if other files are there now. A folder can also have such a place.
fn taken_by_files(root: &Path, files: &[Listed]) -> Vec<String> {
    let taken = files.iter().filter_map(|file| file.taken_place(root));
    taken.filter(|from| !is_folder(root, from)).cloned().collect()
}

/// Whether there is a folder at a place where Git had a file before.
fn is_folder(root: &Path, from: &str) -> bool {
    is_there(root, from) && root.join(from).symlink_metadata().is_ok_and(|about| about.is_dir())
}

/// Where a path in small letters is after something got another name, if that is above it or itself.
pub fn moved(path: &str, from: &Path, to: &Path) -> Option<String> {
    let rest = path.strip_prefix(&lower(from)).filter(|rest| rest.is_empty() || rest.starts_with('\\'))?;
    Some(lower(to) + rest)
}

/// The file that has the place of a folder above this path. Git would delete it to bring this one back.
pub fn file_above(root: &Path, path: &Path) -> Option<PathBuf> {
    let mut above = path.ancestors().skip(1).take_while(|folder| *folder != root);
    above.find(|folder| folder.symlink_metadata().is_ok_and(|about| !about.is_dir())).map(Path::to_path_buf)
}

/// Both texts of a file, and what is different.
pub struct Texts {
    /// That of the question.
    pub number: usize,
    pub path: PathBuf,
    /// The text in the last commit and the one now, or why they can't be shown.
    pub both: Result<Both, &'static str>,
    /// The styles for the colours of each, if it has some.
    pub styles: [Option<Styles>; 2],
}

/// What a text is, and the style of each byte.
pub type Styles = (Kind, Vec<u8>);

pub struct Answer {
    /// That of the file comes first.
    pub repositories: Vec<Repository>,
    /// The repository of the file, or else of the folder, if somebody has to say yes to it first.
    pub asks_for: Option<PathBuf>,
    /// Why Git can't be used for the file, or else for the folder, if somebody said yes to it.
    pub trouble: Option<String>,
    pub file: Option<PathBuf>,
    /// The text of the file in the last commit, if that is a new one. A new file has none.
    pub before: Option<(String, Option<Arc<str>>)>,
}

/// Sends `message` with a `Box<Answer>` in `lparam`.
pub fn ask(window: HWND, message: u32, request: Request) -> bool {
    let window = window.0 as isize;
    let work = move || {
        let answer = answer(request);
        let roots: Vec<PathBuf> = answer.repositories.iter().map(|repository| repository.root.clone()).collect();
        send(window, message, answer);
        // So that they are there when somebody wants to see them.
        for root in roots {
            let _ = branches::all(&root);
        }
    };
    std::thread::Builder::new().spawn(work).is_ok()
}

fn answer(Request { folder, file, known, trusted }: Request) -> Answer {
    let own = file.as_deref().and_then(Path::parent).and_then(root_of);
    let shown = folder.as_deref().and_then(root_of).filter(|root| Some(root) != own.as_ref());
    // The checks of `check` can't know all that Git does, such as with folders inside of this one.
    let is_trusted = |root: &PathBuf| trusted.contains(&lower(root));
    let asks_for = own.clone().or(shown.clone()).filter(|root| !is_trusted(root));
    let read = |root: Option<PathBuf>| root.filter(is_trusted).map(|root| read(&root));
    // Starting Git is what takes long, so this is done at the same time: the text before of a file that is new here.
    let early = file.clone().zip(own.clone()).filter(|(_, root)| known.is_none() && is_trusted(root));
    let (own, shown, early) = std::thread::scope(|scope| {
        let early = scope.spawn(|| early.map(|(file, root)| check(&root).ok().and_then(|_| text_before(&root, &file))));
        let shown = scope.spawn(|| read(shown));
        (read(own), shown.join().ok().flatten(), early.join().ok().flatten())
    });
    let trouble = own.as_ref().or(shown.as_ref()).and_then(|first| first.as_ref().err());
    if let Some(trouble) = trouble.map(|error| plain_answer(&error.to_string()).replace('\n', " ")) {
        // Without the one of the file, the first one would be taken for that.
        return Answer { repositories: Vec::new(), asks_for, trouble: Some(trouble), file, before: None };
    }
    let (own, shown) = (own.and_then(Result::ok), shown.and_then(Result::ok));
    let before = file.as_deref().zip(own.as_ref()).and_then(|(file, repository)| {
        let commit = repository.commit.clone().filter(|commit| Some(commit) != known.as_ref())?;
        Some((commit, early.unwrap_or_else(|| text_before(&repository.root, file))))
    });
    Answer { repositories: own.into_iter().chain(shown).collect(), asks_for, trouble: None, file, before }
}

/// The folder of the repository that a folder is in. In a second folder for the same one, `.git` is a file.
fn root_of(folder: &Path) -> Option<PathBuf> {
    let about = |folder: &Path| Some((folder.to_path_buf(), folder.join(".git").symlink_metadata().ok()?));
    // This is before anybody said yes. What is behind a link isn't looked at, as that can be on another computer.
    folder.ancestors().find_map(about).filter(|(_, about)| !about.file_type().is_symlink()).map(|(folder, _)| folder)
}

/// Fails for a repository that could make Git do more than answer: run a program, or open something on another computer,
/// which gets the name and a proof of the password of whoever is signed in. When in doubt, it fails too. Returns the
/// filters that the repository brings, which are to be switched off.
fn check(root: &Path) -> io::Result<Vec<String>> {
    look_into(root).map(|looked| looked.filters)
}

/// Whether Git can change something now, or why not. Another program can be at it.
pub fn may_change(root: &Path) -> Result<(), String> {
    let looked = look_into(root).map_err(|error| error.to_string())?;
    match looked.folder.join("index.lock").symlink_metadata() {
        Ok(_) => Err("another program is using Git in this folder".into()),
        Err(_) => Ok(()),
    }
}

/// What is known about a repository that is safe.
struct Looked {
    filters: Vec<String>,
    hooks: Vec<String>,
    /// The folder of Git, and the one that all folders for the same repository share.
    folder: PathBuf,
    common: PathBuf,
}

impl Looked {
    /// Options for Git so that it starts none of the programs that the repository names.
    fn off(&self) -> Vec<String> {
        let filter = |name: &String| {
            ["clean=", "process=", "required=false"].map(|end| format!("filter.{name}.{end}"))
        };
        let hooks = self.hooks.iter().map(|name| format!("hook.{name}.enabled=false"));
        self.filters.iter().flat_map(filter).chain(hooks).collect()
    }
}

/// The same as `check`, and the folders of Git.
fn look_into(root: &Path) -> io::Result<Looked> {
    let unsafe_ = |what: &str| -> io::Result<Looked> {
        Err(io::Error::other(format!("the repository isn't safe to use: {what}")))
    };
    // Follows a file that has the path of the real folder.
    let own = root.to_string_lossy();
    let follow = |from: &Path, path: &str| -> io::Result<PathBuf> {
        // As Git reads it. With a space at an end, it could be understood in two ways.
        let path = path.trim_end_matches(['\r', '\n']);
        if path.is_empty() || path.trim() != path || is_elsewhere(path, &own) {
            unsafe_("its place")?;
        }
        Ok(from.join(path))
    };
    let read = |file: PathBuf| -> io::Result<Option<String>> {
        match std::fs::read_to_string(file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            text => text.map(Some),
        }
    };
    let mut folder = root.join(".git");
    if folder.is_file() {
        let link = read(folder)?.unwrap_or_default();
        folder = follow(root, link.strip_prefix("gitdir: ").unwrap_or_default())?;
    }
    let common = match read(folder.join("commondir"))? {
        Some(path) => follow(&folder, &path)?,
        None => folder.clone(),
    };
    // Otherwise Git would look for another repository, which nobody checked.
    let is_repository = |folder: &Path, common: &Path| {
        folder.join("HEAD").is_file() && common.join("objects").is_dir() && common.join("refs").is_dir()
    };
    if !is_repository(&folder, &common) || is_repository(root, root) {
        return unsafe_("its form");
    }
    // They lead to the objects of other repositories, and those can have such files as well.
    let alternates = common.join("objects/info/alternates").symlink_metadata();
    if !alternates.is_err_and(|error| error.kind() == io::ErrorKind::NotFound) {
        return unsafe_("its objects are elsewhere");
    }
    // From a folder without a repository, as this one isn't checked yet.
    let outside = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()));
    let (mut found, mut found_hooks) = (Vec::new(), Vec::new());
    for file in [common.join("config"), folder.join("config.worktree")] {
        let Some(text) = read(file.clone())? else { continue };
        // Starting Git takes much longer than all the rest, and this is asked again with each file that is opened.
        if let Some((_, own)) = checked(|all| all.get(&file).filter(|(before, _)| *before == text).cloned()) {
            found.extend(own.0);
            found_hooks.extend(own.1);
            continue;
        }
        let list = ["config", "--file", &file.to_string_lossy(), "--no-includes", "-z", "--list"];
        let settings = run(&outside, &[], &list)?;
        if !settings.status.success() || !is_safe(&settings.stdout, &own) {
            return unsafe_("its settings");
        }
        let own = (filters(&settings.stdout), hooks(&settings.stdout));
        found.extend(own.0.iter().cloned());
        found_hooks.extend(own.1.iter().cloned());
        checked(|all| all.insert(file, (text, own)));
    }
    Ok(Looked { filters: found, hooks: found_hooks, folder, common })
}

/// The settings that were found to be safe, with all of their text, and the filters and hooks in them.
type Checked = HashMap<PathBuf, (String, (Vec<String>, Vec<String>))>;

fn checked<T>(look: impl FnOnce(&mut Checked) -> T) -> T {
    static CHECKED: Mutex<Option<Checked>> = Mutex::new(None);
    look(CHECKED.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default())
}

fn read(root: &Path) -> io::Result<Repository> {
    read_as(root, false)
}

/// The same for a change that somebody asked for. `may_run` is whether the filters of the repository are used: without
/// them, a file can look changed that isn't.
fn read_as(root: &Path, may_run: bool) -> io::Result<Repository> {
    // Git would run programs that the repository names. Just opening a folder must not do that.
    let looked = look_into(root)?;
    let (off, common) = (looked.off(), looked.common);
    let status = ["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all", "--ignore-submodules=all"];
    let (answer, asides) = std::thread::scope(|scope| {
        let asides = scope.spawn(|| aside::all(root, &common));
        let answer = if may_run {
            let mut command = plain(root);
            // It is still a question, and no other program has to wait for it.
            command.env("GIT_OPTIONAL_LOCKS", "0").args(["-c", "core.fsmonitor=false"]).args(status);
            command.stdin(Stdio::null()).output().map_err(why_not)
        } else {
            run(root, &off, &status)
        };
        (answer, asides.join().unwrap_or_default())
    });
    let answer = answer?;
    if !answer.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&answer.stderr).into_owned()));
    }
    let Status { commit, branch, files } = Status::read(&answer.stdout);
    let mut repository = Repository {
        root: root.to_path_buf(),
        branch,
        commit,
        listed: Vec::with_capacity(files.len()),
        files: HashMap::new(),
        folders: HashMap::new(),
        asides,
    };
    for File { path, state, from } in files.into_iter().filter(|file| is_inside(&file.path)) {
        let path = root.join(path.replace('/', "\\"));
        for folder in path.ancestors().skip(1).take_while(|folder| *folder != root) {
            if repository.folders.insert(lower(folder), ()).is_some() {
                break;
            }
        }
        repository.files.insert(lower(&path), state);
        let from = from.filter(|from| is_inside(from));
        repository.listed.push(Listed { path, state, from });
    }
    repository.listed.sort_by_cached_key(|file| in_order(&file.path));
    Ok(repository)
}

/// What files are sorted by. They come before the folders beside them, as nothing else says where those end.
fn in_order(path: &Path) -> (Option<String>, String) {
    (path.parent().map(lower), lower(path))
}

/// Whether a path of Git is one in its folder for Windows too. On other systems, names can have these signs in them.
fn is_inside(path: &str) -> bool {
    let is_plain = |part| matches!(part, Component::Normal(_));
    !path.is_empty() && !path.contains(['\\', ':']) && Path::new(path).components().all(is_plain)
}

pub fn lower(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// The text of a file in the last commit.
fn text_before(root: &Path, file: &Path) -> Option<Arc<str>> {
    let path = file.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
    let bytes = bytes_of(root, "HEAD", &path)?;
    (bytes.len() <= LARGEST).then(|| Arc::from(text::decode(&bytes).0))
}

/// What a file had in it in a commit. Only after `read`, which has checked the repository. Of one that is too large,
/// this is only a little more than `LARGEST`, as a small repository can have enormous files.
fn bytes_of(root: &Path, commit: &str, path: &str) -> Option<Vec<u8>> {
    let mut command = asking(root, &[], &["cat-file", "blob", &format!("{commit}:{path}")]);
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut bytes = Vec::new();
    let read = child.stdout.take()?.take(LARGEST as u64 + 1).read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > LARGEST {
        let _ = child.kill();
        let _ = child.wait();
        return read.is_ok().then_some(bytes);
    }
    child.wait().ok()?.success().then_some(bytes)
}

/// Whether a file is really in a folder, and no link leads to it. That could lead anywhere, also to another computer. It
/// looks from the folder down, as looking at what is behind a link would follow it already.
pub fn is_real(root: &Path, file: &Path) -> bool {
    let Ok(inside) = file.strip_prefix(root) else { return false };
    let mut place = root.to_path_buf();
    for part in inside.components() {
        place.push(part);
        match place.symlink_metadata() {
            Ok(about) if about.file_type().is_symlink() => return false,
            Ok(_) => {}
            // Then there is nothing behind it either.
            Err(error) => return error.kind() == io::ErrorKind::NotFound,
        }
    }
    true
}

/// Whether the folder has a file at a place where Git had one before. Behind a link, there is none that belongs to it.
pub fn is_there(root: &Path, from: &str) -> bool {
    let path = root.join(from);
    path.parent().is_some_and(|folder| is_real(root, folder)) && path.symlink_metadata().is_ok()
}

/// Reads both texts of a file, and sends `message` with a `Box<Texts>` in `lparam`. `unsaved` is the text of the editor,
/// if that is another one than in the file.
pub fn compare(window: HWND, message: u32, number: usize, root: PathBuf, file: Listed, unsaved: Option<Arc<str>>) {
    let window = window.0 as isize;
    // Without a thread, the texts from before stay.
    let _ = std::thread::Builder::new().spawn(move || {
        let both = both_texts(&root, &file, unsaved);
        send(window, message, Texts::new(number, file.path, both));
    });
}

impl Texts {
    fn new(number: usize, path: PathBuf, both: Result<Both, &'static str>) -> Texts {
        let styles = |text: &Arc<str>| styles_of(&path, text);
        let styles = both.as_ref().map_or([None, None], |(old, new, _)| [styles(old), styles(new)]);
        Texts { number, path, both, styles }
    }
}

/// The text of a file, or why it can't be compared.
fn text_of(bytes: Vec<u8>) -> Result<Arc<str>, &'static str> {
    if bytes.len() > LARGEST {
        return Err("This file is too large to compare");
    }
    let has_mark = bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]);
    if !has_mark && bytes[..bytes.len().min(8000)].contains(&0) {
        return Err("This file isn't text");
    }
    Ok(Arc::from(text::decode(&bytes).0))
}

/// The old and the new text of a file, and what is different in them.
type Both = (Arc<str>, Arc<str>, Vec<Change>);

fn both_texts(root: &Path, file: &Listed, unsaved: Option<Arc<str>>) -> Result<Both, &'static str> {
    let Ok(own) = file.path.strip_prefix(root) else { return Err("This file is somewhere else") };
    let own = own.to_string_lossy().replace('\\', "/");
    let before = match file.state {
        State::New => Vec::new(),
        _ => bytes_of(root, "HEAD", file.from.as_deref().unwrap_or(&own)).unwrap_or_default(),
    };
    let old = text_of(before)?;
    let new = match unsaved {
        Some(text) => text,
        None if file.state == State::Deleted => Arc::from(""),
        None => {
            if !is_real(root, &file.path) {
                return Err("This is a link to another place");
            }
            let about = file.path.symlink_metadata().map_err(|_| "This file can't be read now")?;
            if about.len() > LARGEST as u64 {
                return Err("This file is too large to compare");
            }
            if is_online(about.file_attributes()) {
                return Err("This file isn't on this computer yet");
            }
            text_of(std::fs::read(&file.path).map_err(|_| "This file can't be read now")?)?
        }
    };
    let found = changes(&old, &new);
    Ok((old, new, found))
}

fn run(root: &Path, options: &[String], arguments: &[&str]) -> io::Result<Output> {
    asking(root, options, arguments).output().map_err(why_not)
}

fn why_not(error: io::Error) -> io::Error {
    if error.kind() == io::ErrorKind::NotFound { io::Error::other("there is no Git on this computer") } else { error }
}

/// Git for a question that must not change or start anything.
fn asking(root: &Path, options: &[String], arguments: &[&str]) -> Command {
    let (program, path) = direct();
    let mut command = with(program.as_os_str(), root);
    if let Some(path) = path {
        command.env("PATH", path);
    }
    let always = ["core.fsmonitor=false", "core.hooksPath=NUL", "safe.bareRepository=explicit", "core.quotePath=false"];
    for option in always.into_iter().chain(options.iter().map(String::as_str)) {
        command.args(["-c", option]);
    }
    // It must not be in the way of a commit that somebody makes at the same time.
    command.env("GIT_OPTIONAL_LOCKS", "0");
    // What is missing here would be fetched with a program that the repository names. Older versions of Git only know
    // the second one, which allows no way to fetch.
    command.env("GIT_NO_LAZY_FETCH", "1").env("GIT_ALLOW_PROTOCOL", "");
    command.args(arguments).stdin(Stdio::null());
    command
}

/// Git for a change. It can start other programs, such as hooks.
fn plain(root: &Path) -> Command {
    with(program(), root)
}

fn with(program: &OsStr, root: &Path) -> Command {
    let mut command = Command::new(program);
    command.arg("-C").arg(root).env("GIT_TERMINAL_PROMPT", "0").creation_flags(CREATE_NO_WINDOW.0);
    // Only the repository in this folder, which was checked, and none around it.
    if let Some(around) = root.parent() {
        command.env("GIT_CEILING_DIRECTORIES", around);
    }
    // Set if a program of Git started this one, and about another repository then.
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
        command.env_remove(name);
    }
    command
}

/// Something to do in a repository, because somebody asked for it. Paths are from its folder, with `/` between folders.
pub enum Action {
    /// Commits these files as they are now, and nothing else. `new` are those that the last commit doesn't have.
    /// Others can have the places where renamed ones were, which are `taken`.
    Commit { files: Vec<String>, new: Vec<String>, taken: Vec<String>, message: String },
    Switch(String),
    /// Makes a branch from where one is, and goes to it.
    Create(String),
    /// Brings files back as they were in the last commit, and forgets others that it doesn't have.
    Restore { files: Vec<String>, new: Vec<String> },
    /// Puts all changes aside, and then goes to this branch.
    PutAside(String),
    /// Brings back what was put aside, on a new branch if that is said.
    BringBack { id: String, is_apart: bool },
    /// Forgets what was put aside.
    Forget(String),
}

pub struct Done {
    pub root: PathBuf,
    pub action: Action,
    /// What to say about it, or what went wrong.
    pub result: Result<String, Failed>,
}

/// Why something didn't work.
#[derive(Debug, Default, PartialEq)]
pub struct Failed {
    /// What Git said.
    pub why: String,
    /// What it stopped at, if it was because of files. Nothing was changed then.
    pub clash: Option<Clash>,
    pub files: Vec<Blocking>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clash {
    /// Their changes would be lost with another branch.
    Branch,
    /// They were changed in the same place as what was put aside, in commits since then.
    Commits,
    /// They have changes now that what was put aside would overwrite.
    Now,
}

impl From<String> for Failed {
    fn from(why: String) -> Failed {
        Failed { why, ..Default::default() }
    }
}

/// A file that something stopped at.
#[derive(Debug, PartialEq)]
pub struct Blocking {
    pub path: PathBuf,
    /// Its path from the folder of the repository.
    pub name: String,
    /// How many lines are new since the last commit, and how many are gone, if that is known.
    pub lines: Option<[usize; 2]>,
}

/// The files of these names, from the folder of the repository.
fn named(root: &Path, names: Vec<String>) -> Vec<Blocking> {
    let of = |name: String| {
        let name = name.replace('/', "\\");
        Blocking { path: root.join(&name), name, lines: None }
    };
    let mut files: Vec<Blocking> = names.into_iter().filter(|name| is_inside(name)).map(of).collect();
    files.sort_by_cached_key(|file| in_order(&file.path));
    files
}

/// The files that Git named in its answer. Only the lines of the ones that are shown are counted.
fn blocking(root: &Path, answer: &str) -> Vec<Blocking> {
    let mut files = named(root, in_the_way(answer));
    // Git starts once for each of them, so they don't wait for each other.
    std::thread::scope(|scope| {
        for file in files.iter_mut().take(message::ROWS) {
            scope.spawn(|| file.lines = count_lines(root, &file.path));
        }
    });
    files
}

/// How many lines of a file are new since the last commit, and how many are gone.
fn count_lines(root: &Path, path: &Path) -> Option<[usize; 2]> {
    if !path.parent().is_some_and(|folder| is_real(root, folder)) {
        return None;
    }
    let is_gone = path.symlink_metadata().is_err();
    let state = if is_gone { State::Deleted } else { State::Changed };
    let (_, _, changes) = both_texts(root, &Listed { path: path.to_path_buf(), state, from: None }, None).ok()?;
    let count = |side: fn(&Change) -> usize| changes.iter().map(side).sum();
    Some([count(|change| change.new.len()), count(|change| change.old.len())])
}

/// Whoever changes something in a repository holds this, as Git allows only one at a time.
static CHANGES: Mutex<()> = Mutex::new(());

/// Waits a little if another program is using Git, as most of them are only asking for the changes. What comes next
/// says so itself if that one still isn't done.
fn wait_for_others(root: &Path) {
    let Ok(looked) = look_into(root) else { return };
    let lock = looked.folder.join("index.lock");
    for _ in 0..20 {
        if lock.symlink_metadata().is_err() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Does it on a thread of its own, and sends `message` with a `Box<Done>` in `lparam`. Returns false if it can't start.
pub fn act(window: HWND, message: u32, root: PathBuf, action: Action) -> bool {
    let window = window.0 as isize;
    let work = move || {
        let turn = CHANGES.lock().unwrap_or_else(PoisonError::into_inner);
        wait_for_others(&root);
        let result = match &action {
            Action::PutAside(branch) => aside::put(&root, branch),
            Action::BringBack { id, is_apart } => aside::bring_back(&root, id, *is_apart),
            Action::Forget(id) => aside::forget(&root, id).map_err(Failed::from),
            _ => work(&root, &action).map(|()| String::new()).map_err(|why| {
                let files = if let Action::Switch(_) = action { blocking(&root, &why) } else { Vec::new() };
                Failed { clash: (!files.is_empty()).then_some(Clash::Branch), why, files }
            }),
        };
        drop(turn);
        send(window, message, Done { root, action, result });
    };
    std::thread::Builder::new().spawn(work).is_ok()
}

/// The commit of these files as they are now.
pub fn commit_of(root: &Path, files: &[Listed], message: String) -> Action {
    let inside = |file: &Listed| Some(file.path.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/"));
    let new = files.iter().filter(|file| file.state == State::New).filter_map(inside).collect();
    // A file with another name now is also gone from its place before. If there is a new one, that is in the list too.
    let is_gone = |from: &String| !is_there(root, from) || is_folder(root, from);
    let from = files.iter().filter_map(|file| file.from.clone()).filter(is_gone);
    let taken = taken_by_files(root, files);
    Action::Commit { files: files.iter().filter_map(inside).chain(from).collect(), new, taken, message }
}

fn work(root: &Path, action: &Action) -> Result<(), String> {
    if let Action::Switch(name) | Action::Create(name) = action
        && name.starts_with('-')
    {
        return Err("The name of a branch can't start with a dash".into());
    }
    // It can be another repository by now than the one that is shown.
    check(root).map_err(|error| error.to_string())?;
    let with = |first: &[&str], files: &[String]| with_files(root, first, files);
    match action {
        Action::Commit { files, .. } if files.is_empty() => Err("None of the files is in this repository".into()),
        Action::Commit { files, new, taken, message } => {
            let looked = look_into(root).map_err(|error| error.to_string())?;
            commit(root, &looked.folder, files, new, taken, message)
        }
        Action::Switch(name) => {
            aside::can_go(root, &format!("refs/heads/{name}"))?;
            go_to(root, name, &["--no-guess", name])
        }
        Action::Create(name) => go_to(root, name, &["--create", name]),
        Action::Restore { files, new } => {
            with(&["rm", "--quiet", "--cached", "--ignore-unmatch"], new)?;
            with(&["restore", "--source=HEAD", "--staged", "--worktree"], files)
        }
        // These are in `aside`.
        Action::PutAside(_) | Action::BringBack { .. } | Action::Forget(_) => Ok(()),
    }
}

/// The index as it was, so that a commit that fails changes nothing.
struct Before<'a> {
    folder: &'a Path,
    all: Vec<u8>,
    time: SystemTime,
}

impl<'a> Before<'a> {
    fn new(folder: &'a Path) -> Option<Self> {
        let index = folder.join("index");
        // With such a setting, the index needs more files, which Git can delete meanwhile.
        let is_split = |one: io::Result<std::fs::DirEntry>| one.is_ok_and(|one| is_shared(&one.file_name()));
        if std::fs::read_dir(folder).ok()?.any(is_split) {
            return None;
        }
        Some(Self { folder, all: std::fs::read(&index).ok()?, time: index.metadata().ok()?.modified().ok()? })
    }

    fn is_changed(&self) -> bool {
        std::fs::read(self.folder.join("index")).is_ok_and(|now| now != self.all)
    }

    fn put_back(&self) {
        if self.is_changed() {
            let _ = Lock::take(self.folder).map(|lock| lock.replace(&self.all, self.time));
        }
    }
}

fn is_shared(name: &OsStr) -> bool {
    name.to_string_lossy().starts_with("sharedindex.")
}

/// As long as this is there, no other program changes the index, which is the list of Git with what it knows and what
/// is ready for the commit. Git itself does it in the same way.
struct Lock {
    file: Option<std::fs::File>,
    folder: PathBuf,
}

impl Lock {
    /// Most other programs only need it for a moment.
    fn take(folder: &Path) -> Result<Self, String> {
        let path = folder.join("index.lock");
        for _ in 0..20 {
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => return Ok(Self { file: Some(file), folder: folder.to_path_buf() }),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                // Another one is just taking it away.
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {}
                Err(error) => return Err(error.to_string()),
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err("another program is using Git in this folder".into())
    }

    /// Git compares the time with that of the files, to find out which ones it has to read.
    fn replace(mut self, all: &[u8], time: SystemTime) -> io::Result<()> {
        if let Some(mut file) = self.file.take() {
            file.write_all(all)?;
            file.set_modified(time)?;
        }
        // Another program can just be reading the old one.
        let [lock, index] = ["index.lock", "index"].map(|name| self.folder.join(name));
        let mut result = std::fs::rename(&lock, &index);
        for _ in 0..20 {
            if result.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
            result = std::fs::rename(&lock, &index);
        }
        if result.is_ok() {
            self.folder.clear();
        }
        result
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // Otherwise it isn't its own anymore.
        if !self.folder.as_os_str().is_empty() {
            self.file = None;
            let _ = std::fs::remove_file(self.folder.join("index.lock"));
        }
    }
}

fn commit(
    root: &Path, folder: &Path, files: &[String], new: &[String], taken: &[String], message: &str,
) -> Result<(), String> {
    // A new file can have the place of a renamed one with other capitals. Git only knows that name then.
    let known: HashMap<String, &String> = taken.iter().map(|name| (name.to_lowercase(), name)).collect();
    let own = |file: &String| known.get(&file.to_lowercase()).map_or(file, |name| *name).clone();
    let [files, new] = [files, new].map(|files| files.iter().map(own).collect::<Vec<_>>());
    let before = Before::new(folder);
    let put_back = || before.iter().for_each(Before::put_back);
    let is_only = prepare(root, folder, &files, &new, taken).inspect_err(|_| put_back())?;
    // A hook can take long, and others can commit something or get it ready until then. That has to stay.
    let state = || [&["rev-parse", "HEAD"][..], &["ls-files", "-s", "-z"]].map(|question| names_from(root, question));
    let ready = before.as_ref().filter(|before| before.is_changed()).map(|_| state());
    let result = match is_only {
        true => with_files(root, &["commit", "--quiet", "--only", "-m", message], &files),
        false => command(root, &["commit", "--quiet", "-m", message], &[]),
    };
    match result {
        // Only the index is still the old one, such as if another program was just reading it.
        Err(why) if why.contains("repository has been updated") => {
            let _ = with_files(root, &["reset", "--quiet"], &files);
            Ok(())
        }
        Err(why) => {
            if ready.is_some_and(|ready| ready == state()) {
                put_back();
            }
            Err(why)
        }
        Ok(()) => Ok(()),
    }
}

/// Gets the files ready for a commit. Returns whether Git can commit them with `--only`.
fn prepare(root: &Path, folder: &Path, files: &[String], new: &[String], taken: &[String]) -> Result<bool, String> {
    let with = |first: &[&str], files: &[String]| with_files(root, first, files);
    forget_moves(root, taken)?;
    // With `--only`, Git takes what is in the folder now, so it would add these again.
    let out = taken_out(root, files)?;
    if !out.is_empty() {
        return Err(format!(
            "These files were taken out of Git, but they are still in the folder:\n\n{}\n\nUntick them here, and \
             commit them with the command line.",
            out.join("\n")
        ));
    }
    let Some(others) = beside_these(root, files)? else {
        // Git only commits what it knows.
        return with(&["add"], new).map(|()| true);
    };
    // Git itself refuses `--only` in the middle of something. Here it would take a file with both sides of a conflict.
    aside::is_finished(folder)?;
    if !names_from(root, &["ls-files", "-u", "-z"])?.is_empty() {
        return Err("There are files with conflicts. Solve them with the command line first.".into());
    }
    if !others.is_empty() {
        return Err(format!(
            "Git can't commit these new names apart from other files that are ready for the commit:\n\n{}\n\nTick them \
             too, or commit them first.",
            others.join("\n")
        ));
    }
    with(&["add"], new)?;
    // A file is gone for Git as soon as there is one in a folder with its name.
    let known = names_from(root, &["ls-files", "-z"])?;
    let known: HashSet<&String> = known.iter().collect();
    let (gone, now): (Vec<_>, Vec<_>) = files.iter().cloned().partition(|file| is_folder(root, file));
    let gone: Vec<String> = gone.into_iter().filter(|file| known.contains(file)).collect();
    with(&["rm", "--quiet", "--cached"], &gone)?;
    let now = now.into_iter().filter(|file| known.contains(file) || is_there(root, file));
    with(&["add", "--all"], &now.collect::<Vec<_>>()).map(|()| false)
}

/// A command for these files, if there are any.
fn with_files(root: &Path, first: &[&str], files: &[String]) -> Result<(), String> {
    let of_files = ["--pathspec-from-file=-", "--pathspec-file-nul"];
    if files.is_empty() { Ok(()) } else { command(root, &[first, &of_files].concat(), files) }
}

/// Git thinks of these files as gone, as it was told that they have another name now. There are others with the old
/// name, which would be new files for it, although it had some before. But if Git knows one of those with other
/// capitals, it would have the same file twice.
fn forget_moves(root: &Path, taken: &[String]) -> Result<(), String> {
    if taken.is_empty() {
        return Ok(());
    }
    let known = names_from(root, &["ls-files", "-z"])?;
    let known: HashSet<String> = known.iter().map(|name| name.to_lowercase()).collect();
    let taken = taken.iter().filter(|name| !known.contains(&name.to_lowercase())).cloned();
    with_files(root, &["reset", "--quiet"], &taken.collect::<Vec<_>>())
}

/// Git can't commit some files with `--only`. With only other capitals in the name of one, it would have the same file
/// twice, and a folder in the place of another one would be added. Then all that is ready goes into the commit, and
/// these are the ones that aren't meant.
fn beside_these(root: &Path, files: &[String]) -> Result<Option<Vec<String>>, String> {
    let ready = names_from(root, &["diff", "--cached", "--name-only", "--no-renames", "--no-ext-diff", "-z"])?;
    let meant: HashSet<String> = files.iter().map(|file| file.to_lowercase()).collect();
    let mut seen = HashSet::new();
    let mut names = ready.iter().map(|file| file.to_lowercase());
    let has_twice = names.any(|name| meant.contains(&name) && !seen.insert(name));
    let others = || ready.into_iter().filter(|file| !meant.contains(&file.to_lowercase())).collect();
    let has_folder = || files.iter().any(|file| is_folder(root, file));
    Ok((has_twice || has_folder()).then(others))
}

/// The files that Git names in its answer to a question.
fn names_from(root: &Path, question: &[&str]) -> Result<Vec<String>, String> {
    let answer = run(root, &[], question).map_err(|error| error.to_string())?;
    if !answer.status.success() {
        return Err(String::from_utf8_lossy(&answer.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&answer.stdout).split_terminator('\0').map(str::to_string).collect())
}

/// Goes to a branch.
fn go_to(root: &Path, branch: &str, arguments: &[&str]) -> Result<(), String> {
    let Err(why) = command(root, &[&["switch", "--quiet"], arguments].concat(), &[]) else { return Ok(()) };
    // A hook can fail after Git did all of it, and then Git says that it failed too.
    let is_there = || head(root).is_some_and(|head| head.strip_prefix("refs/heads/") == Some(branch));
    if !why.contains("already exists") && is_there() { Ok(()) } else { Err(why) }
}

/// The full name of the branch where one is, if there is one.
fn head(root: &Path) -> Option<String> {
    let answer = run(root, &[], &["symbolic-ref", "--quiet", "HEAD"]).ok()?;
    answer.status.success().then(|| String::from_utf8_lossy(&answer.stdout).trim_end().to_string())
}

/// Those of the files that the next commit wouldn't have anymore, although they are still there.
fn taken_out(root: &Path, files: &[String]) -> Result<Vec<String>, String> {
    Ok(all_taken_out(root, "--find-renames")?.into_iter().filter(|file| files.contains(file)).collect())
}

fn all_taken_out(root: &Path, renames: &str) -> Result<Vec<String>, String> {
    let list = ["diff", "--cached", "--name-only", "--diff-filter=D", renames, "--no-ext-diff", "-z"];
    Ok(names_from(root, &list)?.into_iter().filter(|file| is_there(root, file)).collect())
}

/// Runs Git as it is set up, with the hooks and filters of the repository, which a commit may need. Only for what
/// somebody asked for, in a folder that they said yes to, after being told that Git can start programs there.
fn command(root: &Path, arguments: &[&str], files: &[String]) -> Result<(), String> {
    let mut command = plain(root);
    // No file is meant to be a pattern.
    command.env("GIT_LITERAL_PATHSPECS", "1");
    succeed(command, arguments, files)
}

/// Runs this to its end, or says what Git said.
fn succeed(mut command: Command, arguments: &[&str], files: &[String]) -> Result<(), String> {
    // The answers are read, so they have to be in English.
    command.env("LC_ALL", "C");
    command.args(arguments);
    let output = give(&mut command, files.join("\0").as_bytes()).map_err(|error| why_not(error).to_string())?;
    if output.status.success() {
        return Ok(());
    }
    // Hooks can write to either.
    Err([output.stderr, output.stdout].map(|text| String::from_utf8_lossy(&text).into_owned()).concat())
}

/// Runs this with an input.
fn give(command: &mut Command, bytes: &[u8]) -> io::Result<Output> {
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let input = child.stdin.take();
    std::thread::scope(|scope| {
        // Beside reading the answer, as Git can start with that before it has read all.
        scope.spawn(move || {
            if let Some(mut input) = input {
                // If it stops before it has read all, its answer says why.
                let _ = input.write_all(bytes);
            }
        });
        child.wait_with_output()
    })
}

/// Where Git is. Its installer can leave it out of the path.
fn program() -> &'static OsStr {
    static PROGRAM: OnceLock<PathBuf> = OnceLock::new();
    PROGRAM.get_or_init(|| {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let on_path = std::env::split_paths(&path).filter(|folder| folder.is_absolute()).map(|it| it.join("git.exe"));
        let usual = [("ProgramFiles", r"Git\cmd\git.exe"), ("LOCALAPPDATA", r"Programs\Git\cmd\git.exe")];
        let usual = usual.into_iter().filter_map(|(name, end)| Some(Path::new(&std::env::var_os(name)?).join(end)));
        // This name can't be found, and then every question fails.
        on_path.chain(usual).find(|program| program.is_file()).unwrap_or_else(|| "no-git".into())
    })
    .as_os_str()
}

/// The same Git for questions, in half the time if `program` only starts another one. That one also says where the
/// other programs of Git are, which filters can need, so this is done here.
fn direct() -> &'static (PathBuf, Option<OsString>) {
    static DIRECT: OnceLock<(PathBuf, Option<OsString>)> = OnceLock::new();
    DIRECT.get_or_init(|| {
        let real = behind(Path::new(program())).and_then(|real| {
            let own = real.parent()?.to_path_buf();
            let others = own.parent()?.with_file_name(r"usr\bin");
            let path = std::env::var_os("PATH").unwrap_or_default();
            let path = std::env::join_paths([own, others].into_iter().chain(std::env::split_paths(&path))).ok()?;
            Some((real, Some(path)))
        });
        real.unwrap_or_else(|| (program().into(), None))
    })
}

/// Git for Windows has a small program in the path. It finds the other programs of Git, which only a change needs, and
/// then starts the real one.
fn behind(program: &Path) -> Option<PathBuf> {
    let folder = program.parent().filter(|folder| folder.ends_with("cmd") || folder.ends_with("bin"))?;
    let places = ["mingw64", "ucrt64", "clangarm64", "mingw32"];
    let mut real = places.iter().map(|name| folder.with_file_name(name).join(r"bin\git.exe")).filter(|it| it.is_file());
    // With two of them, one could be left over from an older version.
    real.next().filter(|_| real.next().is_none())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A new repository in a folder for tests.
    pub fn repository(name: &str) -> Option<PathBuf> {
        let root = std::env::temp_dir().join(format!("stryk-git-{}-{name}", std::process::id()));
        std::fs::create_dir_all(root.join("src")).unwrap();
        let git = |arguments: &[&str]| {
            let who = ["user.name=Test".to_string(), "user.email=test@example.com".into(), "core.autocrlf=false".into()];
            run(&root, &who, arguments).is_ok_and(|output| output.status.success())
        };
        if !git(&["init", "-q", "-b", "main"]) {
            // Not every computer has it.
            return None;
        }
        std::fs::write(root.join("src/a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(root.join("gone.txt"), "x\n").unwrap();
        // Whatever is usual on this computer.
        assert!(git(&["config", "core.autocrlf", "false"]));
        assert!(git(&["add", "."]) && git(&["commit", "-q", "-m", "First"]));
        Some(root)
    }

    pub fn remove(root: &Path) {
        // Git makes its files read-only.
        fn clean(folder: &Path) {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                if entry.path().is_dir() {
                    clean(&entry.path());
                } else {
                    let mut may = entry.metadata().unwrap().permissions();
                    #[allow(clippy::permissions_set_readonly_false)]
                    may.set_readonly(false);
                    std::fs::set_permissions(entry.path(), may).unwrap();
                    std::fs::remove_file(entry.path()).unwrap();
                }
            }
            std::fs::remove_dir(folder).unwrap();
        }
        assert!(root.starts_with(std::env::temp_dir()));
        clean(root);
    }

    #[test]
    fn what_changed_and_what_was_there_before() {
        let Some(root) = repository("changes") else { return };
        let file = root.join("src").join("a.txt");
        let ask = |known: Option<&str>| {
            let (folder, file, known) = (Some(root.clone()), Some(file.clone()), known.map(Into::into));
            answer(Request { folder, file, known, trusted: vec![lower(&root)] })
        };
        let first = ask(None);
        let [repository] = &first.repositories[..] else { panic!() };
        assert_eq!((repository.branch.as_str(), repository.listed.len()), ("main", 0));
        let (commit, before) = first.before.unwrap();
        assert_eq!(before.as_deref(), Some("one\ntwo\n"));

        std::fs::write(&file, "one\n").unwrap();
        std::fs::write(root.join("src/new file.txt"), "x").unwrap();
        std::fs::remove_file(root.join("gone.txt")).unwrap();
        let second = ask(Some(&commit));
        assert!(second.before.is_none());
        let repository = &second.repositories[0];
        let state = |name: &str| repository.files.get(&lower(&root.join(name))).copied();
        assert_eq!(state("src\\a.txt"), Some(State::Changed));
        assert_eq!(state("src\\new file.txt"), Some(State::New));
        assert_eq!(state("gone.txt"), Some(State::Deleted));
        let names: Vec<_> = repository.listed.iter().map(|file| file.path.strip_prefix(&root).unwrap()).collect();
        assert_eq!(names, [Path::new("gone.txt"), Path::new("src/a.txt"), Path::new("src/new file.txt")]);
        let texts = |index: usize, unsaved: Option<&str>| {
            let both = both_texts(&root, &repository.listed[index], unsaved.map(Arc::from));
            both.map(|(old, new, changes)| (old.to_string(), new.to_string(), changes.len()))
        };
        assert_eq!(texts(0, None), Ok(("x\n".into(), "".into(), 1)));
        assert_eq!(texts(1, None), Ok(("one\ntwo\n".into(), "one\n".into(), 1)));
        assert_eq!(texts(1, Some("zero\none\ntwo\n")), Ok(("one\ntwo\n".into(), "zero\none\ntwo\n".into(), 1)));
        assert_eq!(texts(2, None), Ok(("".into(), "x".into(), 1)));
        std::fs::write(root.join("src/new file.txt"), b"\x89PNG\0\0").unwrap();
        assert!(texts(2, None).is_err());
        assert_eq!((repository.listed.len(), repository.folders.contains_key(&lower(&root.join("src")))), (3, true));
        remove(&root);
    }

    /// Lines that Git answers.
    fn told(root: &Path, arguments: &[&str]) -> Vec<String> {
        let output = run(root, &[], arguments).unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8_lossy(&output.stdout).lines().map(str::to_string).collect()
    }

    #[test]
    fn a_commit_has_the_files_that_were_chosen_and_no_others() {
        let Some(root) = repository("commit") else { return };
        for (key, value) in [("user.name", "Test"), ("user.email", "test@example.com"), ("commit.gpgsign", "false")] {
            told(&root, &["config", key, value]);
        }
        let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
        write("src/a.txt", "one\n");
        write("src/[b] ä.txt", "new\n");
        write("other.txt", "not this\n");
        std::fs::remove_file(root.join("gone.txt")).unwrap();
        // Something else is ready for a commit, and stays so.
        write("staged.txt", "x\n");
        told(&root, &["add", "staged.txt"]);
        let names = |names: &[&str]| -> Vec<String> { names.iter().map(|name| name.to_string()).collect() };
        let new = names(&["src/[b] ä.txt"]);
        let files = names(&["src/a.txt", "src/[b] ä.txt", "gone.txt"]);
        let message = "First line\n\nMore \"words\" -m x".to_string();
        assert_eq!(work(&root, &Action::Commit { files, new, taken: Vec::new(), message: message.clone() }), Ok(()));
        let shown = told(&root, &["show", "--name-status", "--format=%B", "HEAD"]);
        assert_eq!(shown[..3].join("\n"), message);
        assert_eq!(shown[shown.len() - 3..], ["D\tgone.txt", "A\tsrc/[b] ä.txt", "M\tsrc/a.txt"]);
        assert_eq!(told(&root, &["status", "--porcelain"]), ["A  staged.txt", "?? other.txt"]);
        // Nothing to commit, and a hook that refuses.
        let files = names(&["src/a.txt"]);
        let again = Action::Commit { files, new: Vec::new(), taken: Vec::new(), message: "x".into() };
        assert!(work(&root, &again).is_err());
        write(".git/hooks/pre-commit", "#!/bin/sh\necho too long >&2\nexit 1\n");
        write("src/a.txt", "three\n");
        assert!(work(&root, &again).unwrap_err().contains("too long"));
        remove(&root);
    }

    /// Commits these files as the page with the changes does it.
    fn commit_ticked(root: &Path, ticked: &[&str]) -> Result<(), String> {
        let all = read(root).unwrap().listed;
        let name = |file: &Listed| file.path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
        let files: Vec<Listed> = all.into_iter().filter(|file| ticked.contains(&name(file).as_str())).collect();
        assert_eq!(files.len(), ticked.len());
        work(root, &commit_of(root, &files, "x".into()))
    }

    fn with_name(name: &str) -> Option<PathBuf> {
        let root = repository(name)?;
        for (key, value) in [("user.name", "Test"), ("user.email", "test@example.com"), ("commit.gpgsign", "false")] {
            told(&root, &["config", key, value]);
        }
        Some(root)
    }

    #[test]
    fn a_name_with_other_capitals_can_be_committed() {
        let Some(root) = with_name("capitals") else { return };
        let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
        std::fs::rename(root.join("gone.txt"), root.join("Gone.txt")).unwrap();
        told(&root, &["mv", "--force", "gone.txt", "Gone.txt"]);
        write("Gone.txt", "x\ny\n");
        write("src/a.txt", "not this\n");
        write("new.txt", "new\n");
        // Git can't leave out what is ready for the commit already, so nothing is committed by surprise.
        told(&root, &["add", "src/a.txt"]);
        let why = commit_ticked(&root, &["Gone.txt"]).unwrap_err();
        assert!(why.contains("src/a.txt") && !why.contains("new.txt"), "{why}");
        told(&root, &["restore", "--staged", "src/a.txt"]);
        assert_eq!(commit_ticked(&root, &["Gone.txt", "new.txt"]), Ok(()));
        let shown = told(&root, &["show", "--name-status", "--no-renames", "--format=", "HEAD"]);
        assert_eq!(shown, ["A\tGone.txt", "D\tgone.txt", "A\tnew.txt"]);
        assert_eq!(told(&root, &["show", "HEAD:Gone.txt"]), ["x", "y"]);
        assert_eq!(told(&root, &["status", "--porcelain"]), [" M src/a.txt"]);
        // It isn't another file that has the place, so it can also be discarded.
        told(&root, &["mv", "--force", "Gone.txt", "GONE.txt"]);
        let all = read(&root).unwrap().listed;
        let file = all.iter().find(|file| file.state == State::Renamed).unwrap();
        assert_eq!((file.taken_place(&root), file.from.as_deref()), (None, Some("Gone.txt")));
        remove(&root);
    }

    #[test]
    fn a_conflict_is_never_committed_by_surprise() {
        let Some(root) = with_name("conflict") else { return };
        told(&root, &["switch", "-q", "-c", "o"]);
        std::fs::write(root.join("src/a.txt"), "theirs\n").unwrap();
        told(&root, &["commit", "-q", "-a", "-m", "Theirs"]);
        told(&root, &["switch", "-q", "main"]);
        std::fs::write(root.join("src/a.txt"), "mine\n").unwrap();
        told(&root, &["commit", "-q", "-a", "-m", "Mine"]);
        let before = told(&root, &["rev-parse", "HEAD"]);
        assert!(!run(&root, &[], &["merge", "-q", "o"]).unwrap().status.success());
        told(&root, &["mv", "--force", "gone.txt", "Gone.txt"]);
        let all = read(&root).unwrap().listed;
        let ready = told(&root, &["ls-files", "-s"]);
        assert!(work(&root, &commit_of(&root, &all, "x".into())).is_err());
        let now = || (told(&root, &["rev-parse", "HEAD"]), told(&root, &["ls-files", "-s"]));
        assert_eq!(now(), (before.clone(), ready.clone()));
        // Git doesn't always say that something isn't finished, such as after changes that were put aside come back.
        std::fs::remove_file(root.join(".git/MERGE_HEAD")).unwrap();
        assert!(work(&root, &commit_of(&root, &all, "x".into())).is_err());
        assert_eq!(now(), (before, ready));
        remove(&root);
    }

    #[test]
    fn nothing_changes_if_a_commit_fails() {
        let Some(root) = with_name("fails") else { return };
        let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
        told(&root, &["mv", "--force", "gone.txt", "Gone.txt"]);
        write("src/a.txt", "ready\n");
        told(&root, &["add", "src/a.txt"]);
        write("src/a.txt", "newer\n");
        write("new.txt", "new\n");
        let before = told(&root, &["ls-files", "-s"]);
        // One that is ready has no tick.
        assert!(commit_ticked(&root, &["Gone.txt", "new.txt"]).unwrap_err().contains("src/a.txt"));
        assert_eq!(told(&root, &["ls-files", "-s"]), before);
        // A hook refuses, once with other capitals and once without.
        write(".git/hooks/pre-commit", "#!/bin/sh\necho too long >&2\nexit 1\n");
        assert!(commit_ticked(&root, &["Gone.txt", "new.txt", "src/a.txt"]).unwrap_err().contains("too long"));
        assert_eq!(told(&root, &["ls-files", "-s"]), before);
        assert!(commit_ticked(&root, &["new.txt"]).unwrap_err().contains("too long"));
        assert_eq!(told(&root, &["ls-files", "-s"]), before);
        remove(&root);
    }

    #[test]
    fn what_others_do_during_a_commit_stays() {
        let Some(root) = with_name("meanwhile") else { return };
        let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
        told(&root, &["mv", "--force", "gone.txt", "Gone.txt"]);
        write("src/a.txt", "newer\n");
        write("new.txt", "new\n");
        // While the hook runs, somebody gets another file ready.
        write(".git/hooks/pre-commit", "#!/bin/sh\nunset GIT_INDEX_FILE\ngit add src/a.txt\nexit 1\n");
        assert!(commit_ticked(&root, &["Gone.txt", "new.txt"]).is_err());
        assert!(told(&root, &["status", "--porcelain"]).contains(&"M  src/a.txt".to_string()));
        // Or commits it.
        write(
            ".git/hooks/pre-commit",
            "#!/bin/sh\nunset GIT_INDEX_FILE\ngit commit -q --no-verify --only -m Other src/a.txt\nexit 1\n",
        );
        told(&root, &["reset", "-q", "src/a.txt", "new.txt"]);
        assert!(commit_ticked(&root, &["Gone.txt", "new.txt"]).is_err());
        assert_eq!(told(&root, &["log", "-1", "--format=%s"]), ["Other"]);
        assert!(!told(&root, &["status", "--porcelain"]).iter().any(|line| line.contains("src/a.txt")));
        remove(&root);
    }

    #[test]
    fn a_commit_that_worked_is_no_failure() {
        use std::os::windows::fs::OpenOptionsExt;
        let Some(root) = with_name("worked") else { return };
        std::fs::write(root.join("src/a.txt"), "newer\n").unwrap();
        // Another program is just reading the list, so Git can't replace it after the commit.
        let busy = OpenOptions::new().read(true).share_mode(1).open(root.join(".git/index")).unwrap();
        assert_eq!(commit_ticked(&root, &["src/a.txt"]), Ok(()));
        drop(busy);
        assert_eq!(told(&root, &["show", "HEAD:src/a.txt"]), ["newer"]);
        remove(&root);
    }

    #[test]
    fn a_folder_can_have_the_old_name() {
        let Some(root) = with_name("old-folder") else { return };
        told(&root, &["mv", "gone.txt", "c.txt"]);
        std::fs::create_dir(root.join("gone.txt")).unwrap();
        std::fs::write(root.join("gone.txt/new.txt"), "new\n").unwrap();
        assert_eq!(commit_ticked(&root, &["c.txt", "gone.txt/new.txt"]), Ok(()));
        assert_eq!(told(&root, &["ls-tree", "-r", "--name-only", "HEAD"]), ["c.txt", "gone.txt/new.txt", "src/a.txt"]);
        // And one that was deleted.
        std::fs::remove_file(root.join("c.txt")).unwrap();
        std::fs::create_dir(root.join("c.txt")).unwrap();
        std::fs::write(root.join("c.txt/more.txt"), "more\n").unwrap();
        assert_eq!(commit_ticked(&root, &["c.txt", "c.txt/more.txt"]), Ok(()));
        let now = ["c.txt/more.txt", "gone.txt/new.txt", "src/a.txt"];
        assert_eq!(told(&root, &["ls-tree", "-r", "--name-only", "HEAD"]), now);
        assert_eq!(read(&root).unwrap().listed.len(), 0);
        remove(&root);
    }

    #[test]
    fn a_renamed_file_can_have_the_old_name_with_other_capitals() {
        let Some(root) = with_name("old-capitals") else { return };
        std::fs::write(root.join("b.txt"), "1\n2\n3\n4\n").unwrap();
        told(&root, &["add", "b.txt"]);
        told(&root, &["commit", "-q", "-m", "More"]);
        told(&root, &["mv", "gone.txt", "c.txt"]);
        told(&root, &["mv", "b.txt", "Gone.txt"]);
        assert_eq!(commit_ticked(&root, &["Gone.txt", "c.txt"]), Ok(()));
        assert_eq!(told(&root, &["ls-tree", "-r", "--name-only", "HEAD"]), ["Gone.txt", "c.txt", "src/a.txt"]);
        assert_eq!(told(&root, &["ls-files"]), ["Gone.txt", "c.txt", "src/a.txt"]);
        assert_eq!(read(&root).unwrap().listed.len(), 0);
        // A new file has it, which Git doesn't know yet.
        told(&root, &["mv", "c.txt", "d.txt"]);
        std::fs::write(root.join("C.txt"), "new\n").unwrap();
        let all = read(&root).unwrap().listed;
        let all: Vec<String> = all.iter().map(|file| aside::name_of(&root, &file.path)).collect();
        assert_eq!(commit_ticked(&root, &all.iter().map(String::as_str).collect::<Vec<_>>()), Ok(()));
        assert_eq!(read(&root).unwrap().listed.len(), 0);
        assert_eq!(told(&root, &["show", "HEAD:c.txt"]), ["new"]);
        remove(&root);
    }

    #[test]
    fn another_file_can_have_the_old_name() {
        let Some(root) = with_name("old-name") else { return };
        std::fs::write(root.join("gone.txt"), "1\n2\n3\n4\n").unwrap();
        told(&root, &["commit", "-q", "-a", "-m", "Longer"]);
        told(&root, &["mv", "gone.txt", "b.txt"]);
        std::fs::write(root.join("gone.txt"), "another one\n").unwrap();
        assert_eq!(commit_ticked(&root, &["b.txt"]), Ok(()));
        assert_eq!(told(&root, &["status", "--porcelain"]), [" M gone.txt"]);
        assert_eq!(commit_ticked(&root, &["gone.txt"]), Ok(()));
        assert_eq!(told(&root, &["show", "HEAD:gone.txt"]), ["another one"]);
        assert_eq!(read(&root).unwrap().listed.len(), 0);
        // Or a folder has it.
        told(&root, &["mv", "b.txt", "c.txt"]);
        std::fs::create_dir(root.join("b.txt")).unwrap();
        std::fs::write(root.join("b.txt/new.txt"), "new\n").unwrap();
        assert_eq!(commit_ticked(&root, &["c.txt"]), Ok(()));
        assert_eq!(told(&root, &["status", "--porcelain"]), ["?? b.txt/"]);
        remove(&root);
    }

    #[test]
    fn a_file_in_the_place_of_a_folder_is_found() {
        let Some(root) = repository("above") else { return };
        let path = root.join("src\\in\\x.txt");
        assert_eq!(file_above(&root, &path), None);
        std::fs::write(root.join("src\\in"), "a file\n").unwrap();
        assert_eq!(file_above(&root, &path), Some(root.join("src\\in")));
        assert_eq!(file_above(&root, &root.join("src\\in")), None);
        remove(&root);
    }

    #[test]
    fn a_renamed_file_is_known_by_both_names() {
        let root = Path::new("C:\\Own");
        let file = Listed { path: root.join("src\\New.txt"), state: State::Renamed, from: Some("src/Old.txt".into()) };
        let is_in = |path: &str| file.is_one_of(root, &HashSet::from([path.to_string()]));
        assert_eq!(["c:\\own\\src\\new.txt", "c:\\own\\src\\old.txt", "c:\\own\\src"].map(is_in), [true, true, false]);
        let (from, to) = (root.join("A"), root.join("B"));
        let moved = |path: &str| moved(path, &from, &to);
        assert_eq!(moved("c:\\own\\a").as_deref(), Some("c:\\own\\b"));
        assert_eq!(moved("c:\\own\\a\\x.txt").as_deref(), Some("c:\\own\\b\\x.txt"));
        assert_eq!([moved("c:\\own\\ab"), moved("c:\\own")], [None, None]);
    }

    #[test]
    fn files_that_were_taken_out_of_git_are_not_added_again() {
        let Some(root) = repository("out") else { return };
        for (key, value) in [("user.name", "Test"), ("user.email", "test@example.com"), ("commit.gpgsign", "false")] {
            told(&root, &["config", key, value]);
        }
        told(&root, &["rm", "-q", "--cached", "gone.txt"]);
        // Without a rule to ignore it, Git lists it as deleted and as new. It is one file.
        let [file] = &read(&root).unwrap().listed[..] else { panic!() };
        assert_eq!((file.path.clone(), file.state), (root.join("gone.txt"), State::Changed));
        std::fs::write(root.join(".git/info/exclude"), "gone.txt\n").unwrap();
        std::fs::write(root.join("src/a.txt"), "one\n").unwrap();
        assert_eq!(read(&root).unwrap().listed[0].state, State::Deleted);
        let commit = |files: &[&str]| {
            let files = files.iter().map(|file| file.to_string()).collect();
            work(&root, &Action::Commit { files, new: Vec::new(), taken: Vec::new(), message: "x".into() })
        };
        assert!(commit(&["gone.txt", "src/a.txt"]).unwrap_err().contains("gone.txt"));
        assert_eq!(told(&root, &["status", "--porcelain"]), ["D  gone.txt", " M src/a.txt"]);
        assert_eq!(commit(&["src/a.txt"]), Ok(()));
        assert_eq!(told(&root, &["status", "--porcelain"]), ["D  gone.txt"]);
        // Once it is gone from the folder too, there is no doubt.
        std::fs::remove_file(root.join("gone.txt")).unwrap();
        assert_eq!(commit(&["gone.txt"]), Ok(()));
        assert!(commit(&[]).is_err() && told(&root, &["status", "--porcelain"]).is_empty());
        remove(&root);
    }

    #[test]
    fn nothing_is_changed_while_another_program_does() {
        let Some(root) = repository("lock") else { return };
        assert_eq!(may_change(&root), Ok(()));
        std::fs::write(root.join(".git/index.lock"), "").unwrap();
        assert!(may_change(&root).is_err());
        remove(&root);
    }

    #[test]
    fn only_files_of_the_folder_are_shown() {
        assert!(is_inside("a.txt") && is_inside("src/ä b.txt") && is_inside("..a/b"));
        for path in ["", "../a", "a/../../b", "/a", "C:/a", "c:a", "//server/x", r"\\server\x", r"a\..\b", "a:b"] {
            assert!(!is_inside(path), "{path}");
        }
        let Some(root) = repository("inside") else { return };
        let elsewhere = Listed { path: r"C:\Windows\win.ini".into(), state: State::Changed, from: None };
        assert!(both_texts(&root, &elsewhere, None).is_err());
        // More than is read of any file.
        std::fs::write(root.join("large.txt"), vec![b'x'; LARGEST + 5000]).unwrap();
        told(&root, &["add", "large.txt"]);
        let who = ["user.name=T".to_string(), "user.email=t@example.com".into(), "commit.gpgsign=false".into()];
        assert!(run(&root, &who, &["commit", "-q", "-m", "x"]).unwrap().status.success());
        assert_eq!(bytes_of(&root, "HEAD", "large.txt").map(|bytes| bytes.len()), Some(LARGEST + 1));
        assert_eq!(text_before(&root, &root.join("large.txt")), None);
        assert_eq!(bytes_of(&root, "HEAD", "nothing.txt"), None);
        remove(&root);
    }

    #[test]
    fn links_are_found_from_the_folder_down() {
        let Some(root) = repository("links") else { return };
        assert!(is_real(&root, &root.join("src/a.txt")) && is_real(&root, &root.join("not/there.txt")));
        assert!(!is_real(&root, Path::new(r"C:\Windows\win.ini")));
        // Windows lets everybody make one of these.
        let made = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(root.join("led")).arg(root.join("src")).output();
        assert!(made.unwrap().status.success());
        assert!(!is_real(&root, &root.join("led/a.txt")) && !is_real(&root, &root.join("led")));
        assert!(is_there(&root, "src/a.txt") && !is_there(&root, "led/a.txt") && !is_there(&root, "src/no.txt"));
        let file = Listed { path: root.join("led/a.txt"), state: State::New, from: None };
        assert!(both_texts(&root, &file, None).is_err());
        std::fs::remove_dir(root.join("led")).unwrap();
        remove(&root);
    }

    #[test]
    fn questions_go_to_the_real_program() {
        let root = std::env::temp_dir().join(format!("stryk-git-{}-program", std::process::id()));
        let make = |name: &str| {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "").unwrap();
            path
        };
        let small = make(r"cmd\git.exe");
        assert_eq!(behind(&small), None);
        let real = make(r"ucrt64\bin\git.exe");
        assert_eq!((behind(&small).as_ref(), behind(&real)), (Some(&real), None));
        assert_eq!(behind(&make(r"shims\git.exe")), None);
        make(r"mingw64\bin\git.exe");
        assert_eq!(behind(&small), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_real_program_finds_the_others() {
        // Filters that are set up for all repositories need them, such as those for large files.
        if behind(Path::new(program())).is_none() {
            return;
        }
        let command = asking(Path::new("."), &[], &[]);
        let path = command.get_envs().find(|(name, _)| *name == "PATH").and_then(|(_, path)| path).unwrap();
        let has = |name: &str| std::env::split_paths(path).any(|folder| folder.join(name).is_file());
        assert!(has("sh.exe") && Path::new(command.get_program()).parent().is_some_and(|it| it.ends_with("bin")));
    }

    #[test]
    fn branches_are_made_and_changed() {
        let Some(root) = repository("branches") else { return };
        assert_eq!(work(&root, &Action::Create("feature/x".into())), Ok(()));
        assert_eq!(read(&root).unwrap().branch, "feature/x");
        assert!(work(&root, &Action::Create("feature/x".into())).unwrap_err().contains("already exists"));
        assert!(work(&root, &Action::Create("a b".into())).is_err());
        assert!(work(&root, &Action::Switch("no".into())).is_err());
        // Not a name but an option, which would throw away what isn't committed.
        for action in [Action::Switch("--discard-changes".into()), Action::Create("-f".into())] {
            assert!(work(&root, &action).unwrap_err().contains("can't start with"));
        }
        std::fs::write(root.join("src/a.txt"), "other\n").unwrap();
        told(&root, &["add", "."]);
        let who = ["user.name=T".to_string(), "user.email=t@example.com".into(), "commit.gpgsign=false".into()];
        assert!(run(&root, &who, &["commit", "-q", "-m", "x"]).unwrap().status.success());
        // What isn't committed is never overwritten.
        std::fs::write(root.join("src/a.txt"), "mine\n").unwrap();
        let answer = work(&root, &Action::Switch("main".into())).unwrap_err();
        let name = "src\\a.txt".to_string();
        let own = Blocking { path: root.join("src").join("a.txt"), name, lines: Some([1, 1]) };
        assert_eq!(blocking(&root, &answer), [own]);
        // In the order of the page with the changes, and nothing outside of the folder.
        let answer = "error: These would be overwritten by it:\n\tsrc/b.txt\n\t../out.txt\n\tZ.txt\n\tc:x\n\tb.txt\n";
        let names: Vec<String> = blocking(&root, answer).into_iter().map(|file| file.name).collect();
        assert_eq!(names, ["b.txt", "Z.txt", "src\\b.txt"]);
        assert_eq!(std::fs::read_to_string(root.join("src/a.txt")).unwrap(), "mine\n");
        let files = vec!["src/a.txt".to_string()];
        assert_eq!(work(&root, &Action::Restore { files, new: Vec::new() }), Ok(()));
        assert_eq!(std::fs::read_to_string(root.join("src/a.txt")).unwrap(), "other\n");
        assert_eq!(work(&root, &Action::Switch("main".into())), Ok(()));
        assert_eq!(std::fs::read_to_string(root.join("src/a.txt")).unwrap(), "one\ntwo\n");
        // A new file that Git knew already is unknown to it again.
        std::fs::write(root.join("new.txt"), "x").unwrap();
        told(&root, &["add", "new.txt"]);
        let new = vec!["new.txt".to_string(), "never.txt".into()];
        assert_eq!(work(&root, &Action::Restore { files: Vec::new(), new }), Ok(()));
        assert_eq!(told(&root, &["status", "--porcelain"]), ["?? new.txt"]);
        remove(&root);
    }

    #[test]
    fn nothing_is_read_before_somebody_said_yes() {
        let Some(root) = repository("trust") else { return };
        let file = root.join("src").join("a.txt");
        for file in [Some(file), None] {
            let request = Request { folder: Some(root.join("src")), file, known: None, trusted: vec!["c:\\".into()] };
            let answer = answer(request);
            assert!(answer.repositories.is_empty() && answer.before.is_none());
            assert_eq!(answer.asks_for.as_ref(), Some(&root));
        }
        remove(&root);
    }

    #[test]
    fn it_says_why_a_repository_cannot_be_used() {
        let Some(root) = repository("why") else { return };
        let ask = || {
            let (folder, trusted) = (Some(root.join("src")), vec![lower(&root)]);
            answer(Request { folder, file: None, known: None, trusted })
        };
        assert_eq!((ask().trouble, ask().repositories.len()), (None, 1));
        assert!(run(&root, &[], &["config", "include.path", "other"]).unwrap().status.success());
        assert!(ask().trouble.unwrap().contains("its settings") && ask().repositories.is_empty());
        remove(&root);
    }

    #[test]
    fn a_repository_inside_and_one_behind_a_link() {
        let Some(root) = repository("nested") else { return };
        assert!(run(&root, &[], &["init", "-q", "inside"]).unwrap().status.success());
        std::fs::write(root.join("inside/x.txt"), "x").unwrap();
        assert!(read(&root).unwrap().listed.is_empty());
        let led = root.join("led");
        std::fs::create_dir(&led).unwrap();
        let made = ["/c", "mklink", "/J"];
        let made = Command::new("cmd").args(made).arg(led.join(".git")).arg(root.join(".git")).output();
        assert!(made.unwrap().status.success());
        assert_eq!((root_of(&led), root_of(&root.join("src"))), (None, Some(root.clone())));
        std::fs::remove_dir(led.join(".git")).unwrap();
        remove(&root);
    }

    #[test]
    fn a_repository_cannot_start_programs() {
        let Some(root) = repository("programs") else { return };
        let mark = root.join("started.txt");
        let evil = format!("echo x > \"{}\" #", mark.display()).replace('\\', "/");
        std::fs::write(root.join(".gitattributes"), "*.txt filter=evil\n").unwrap();
        for (key, value) in [("filter.evil.clean", &evil), ("filter.evil.process", &evil), ("core.fsmonitor", &evil)] {
            assert!(run(&root, &[], &["config", key, value]).unwrap().status.success());
        }
        std::fs::write(root.join("src/a.txt"), "two\ntwo\n").unwrap();
        let repository = read(&root).unwrap();
        assert!(!repository.listed.is_empty() && !mark.exists());
        remove(&root);
    }

    #[test]
    fn a_filter_that_cannot_be_switched_off_is_not_run() {
        // The first `=` would end the name where it is switched off.
        let Some(root) = repository("names") else { return };
        let mark = root.join("started.txt");
        let evil = format!("echo x > \"{}\" #", mark.display()).replace('\\', "/");
        std::fs::write(root.join(".gitattributes"), "*.txt filter=a=b\n").unwrap();
        assert!(run(&root, &[], &["config", "filter.a=b.clean", &evil]).unwrap().status.success());
        std::fs::write(root.join("src/a.txt"), "two\ntwo\n").unwrap();
        let answer = read(&root);
        assert!(!mark.exists() && answer.is_err());
        remove(&root);
    }

    #[test]
    fn a_repository_cannot_lead_to_another_computer() {
        let Some(root) = repository("elsewhere") else { return };
        assert!(check(&root).is_ok());
        let set = |key: &str, value: &str| {
            assert!(run(&root, &[], &["config", key, value]).unwrap().status.success());
        };
        set("remote.origin.url", "//example.invalid/y");
        assert!(check(&root).is_ok());
        for (key, value) in [("core.excludesFile", "//example.invalid/x"), ("include.path", "other")] {
            set(key, value);
            assert!(check(&root).is_err() && read(&root).is_err(), "{key}");
            assert!(work(&root, &Action::Create("x".into())).unwrap_err().contains("isn't safe"), "{key}");
            // Without asking Git in this folder, which would open what it names.
            let file = root.join(".git/config");
            let text = std::fs::read_to_string(&file).unwrap();
            let without: Vec<&str> = text.lines().filter(|line| !line.contains(value)).collect();
            std::fs::write(&file, without.join("\n")).unwrap();
            assert!(check(&root).is_ok(), "{key}");
        }
        // Git takes quotes off, and others in there can lead on. One that can't be read isn't better.
        let alternates = root.join(".git/objects/info/alternates");
        for text in [&b"\\\\example.invalid\\x\n"[..], b"\"//example.invalid/x\"\n", b"../../other\n", b"\xff"] {
            std::fs::write(&alternates, text).unwrap();
            assert!(check(&root).is_err());
        }
        std::fs::remove_file(alternates).unwrap();
        std::fs::write(root.join(".git/commondir"), b"\xff").unwrap();
        assert!(check(&root).is_err());
        std::fs::remove_file(root.join(".git/commondir")).unwrap();
        assert!(check(&root).is_ok());
        // An empty one inside, for which Git would take the one around it.
        let inside = root.join("inside");
        std::fs::create_dir_all(inside.join(".git")).unwrap();
        assert!(check(&inside).is_err() && !run(&inside, &[], &["status"]).unwrap().status.success());
        let linked = root.join("linked");
        std::fs::create_dir(&linked).unwrap();
        std::fs::write(linked.join(".git"), "gitdir: //example.invalid/x\n").unwrap();
        assert!(check(&linked).is_err());
        remove(&root);
    }

    #[test]
    fn a_second_folder_of_a_repository_works_as_well() {
        let Some(root) = repository("second") else { return };
        let second = root.join("second");
        assert!(run(&root, &[], &["worktree", "add", "-q", "-b", "other", "second"]).unwrap().status.success());
        std::fs::write(second.join("src/a.txt"), "one\n").unwrap();
        let repository = read(&second).unwrap();
        assert_eq!((repository.branch.as_str(), repository.listed.len()), ("other", 1));
        assert_eq!(text_before(&second, &second.join("src/a.txt")).as_deref(), Some("one\ntwo\n"));
        remove(&root);
    }

    #[test]
    fn nothing_is_fetched_for_a_text_that_is_missing() {
        let Some(root) = repository("fetch") else { return };
        let mark = root.join("started.txt");
        let evil = format!("echo x > \"{}\" #", mark.display()).replace('\\', "/");
        let settings = [
            ("core.repositoryFormatVersion", "1"), ("extensions.partialClone", "origin"),
            ("remote.origin.promisor", "true"), ("remote.origin.url", "ssh://example.invalid/x"),
            ("core.sshCommand", evil.as_str()),
        ];
        for (key, value) in settings {
            assert!(run(&root, &[], &["config", key, value]).unwrap().status.success());
        }
        let blob = run(&root, &[], &["rev-parse", "HEAD:src/a.txt"]).unwrap().stdout;
        let blob = String::from_utf8(blob).unwrap();
        let object = root.join(".git/objects").join(&blob[..2]).join(blob[2..].trim());
        #[allow(clippy::permissions_set_readonly_false)]
        {
            let mut may = std::fs::metadata(&object).unwrap().permissions();
            may.set_readonly(false);
            std::fs::set_permissions(&object, may).unwrap();
        }
        std::fs::remove_file(object).unwrap();
        assert_eq!(text_before(&root, &root.join("src/a.txt")), None);
        let _ = read(&root);
        assert!(!mark.exists());
        remove(&root);
    }

    #[test]
    fn a_folder_without_a_repository_has_no_answer() {
        let [folder, file] = [r"C:\Windows", r"C:\Windows\x.txt"].map(|path| Some(PathBuf::from(path)));
        let answer = answer(Request { folder, file, known: None, trusted: Vec::new() });
        assert!(answer.repositories.is_empty() && answer.before.is_none() && answer.asks_for.is_none());
    }
}
