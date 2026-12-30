//! Asks Git what changed since the last commit, on a thread of its own. It uses the Git that is installed. Without one,
//! there is nothing to show.
use std::collections::HashMap;
use std::ffi::OsStr;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, OnceLock};

use mdcore::git::{State, Status, filters};
use mdcore::text;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::folder::send;

/// Larger files are no text that anyone compares.
const LARGEST: usize = 20 << 20;

/// What to ask.
pub struct Request {
    /// The folder that the explorer shows.
    pub folder: Option<PathBuf>,
    /// The file in use, and the commit that its text before is known of.
    pub file: Option<PathBuf>,
    pub known: Option<String>,
}

/// A folder with a repository.
pub struct Repository {
    pub root: PathBuf,
    pub branch: String,
    pub commit: Option<String>,
    /// How many files changed.
    pub count: usize,
    /// The files that changed, by their whole paths in small letters, and the folders that they are in.
    pub files: HashMap<String, State>,
    pub folders: HashMap<String, ()>,
}

pub struct Answer {
    /// That of the file comes first.
    pub repositories: Vec<Repository>,
    pub file: Option<PathBuf>,
    /// The text of the file in the last commit, if that is a new one. A new file has none.
    pub before: Option<(String, Option<Arc<str>>)>,
}

/// Sends `message` with a `Box<Answer>` in `lparam`.
pub fn ask(window: HWND, message: u32, request: Request) -> bool {
    let window = window.0 as isize;
    std::thread::Builder::new().spawn(move || send(window, message, answer(request))).is_ok()
}

fn answer(Request { folder, file, known }: Request) -> Answer {
    let own = file.as_deref().and_then(Path::parent).and_then(root_of);
    let shown = folder.as_deref().and_then(root_of).filter(|root| Some(root) != own.as_ref());
    let read = |root: Option<PathBuf>| root.and_then(|root| read(&root).ok());
    let (own, shown) = (read(own), read(shown));
    let before = file.as_deref().zip(own.as_ref()).and_then(|(file, repository)| {
        let commit = repository.commit.clone().filter(|commit| Some(commit) != known.as_ref())?;
        Some((commit, text_before(&repository.root, file)))
    });
    Answer { repositories: own.into_iter().chain(shown).collect(), file, before }
}

/// The folder of the repository that a folder is in. In a second folder for the same one, `.git` is a file.
fn root_of(folder: &Path) -> Option<PathBuf> {
    folder.ancestors().find(|folder| folder.join(".git").exists()).map(Path::to_path_buf)
}

fn read(root: &Path) -> io::Result<Repository> {
    // Git would run programs that the repository names. Just opening a folder must not do that.
    let config = ["config", "--show-scope", "--includes", "--name-only", "-z", "--get-regexp", r"^filter\."];
    let mut off = Vec::new();
    // Without any, Git calls that an error.
    for name in filters(&run(root, &[], &config)?.stdout) {
        off.extend([format!("filter.{name}.clean="), format!("filter.{name}.process=")]);
        off.push(format!("filter.{name}.required=false"));
    }
    let status = ["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all", "--ignore-submodules=all"];
    let answer = run(root, &off, &status)?;
    if !answer.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&answer.stderr).into_owned()));
    }
    let Status { commit, branch, files } = Status::read(&answer.stdout);
    let mut repository = Repository {
        root: root.to_path_buf(),
        branch,
        commit,
        count: files.len(),
        files: HashMap::new(),
        folders: HashMap::new(),
    };
    for (path, state) in files {
        let path = root.join(path.replace('/', "\\"));
        for folder in path.ancestors().skip(1).take_while(|folder| *folder != root) {
            if repository.folders.insert(lower(folder), ()).is_some() {
                break;
            }
        }
        repository.files.insert(lower(&path), state);
    }
    Ok(repository)
}

pub fn lower(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// The text of a file in the last commit.
fn text_before(root: &Path, file: &Path) -> Option<Arc<str>> {
    let path = file.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
    let answer = run(root, &[], &["cat-file", "blob", &format!("HEAD:{path}")]).ok()?;
    let is_text = answer.status.success() && answer.stdout.len() <= LARGEST;
    is_text.then(|| Arc::from(text::decode(&answer.stdout).0))
}

fn run(root: &Path, options: &[String], arguments: &[&str]) -> io::Result<Output> {
    let mut command = Command::new(program());
    command.arg("-C").arg(root);
    let always = ["core.fsmonitor=false", "core.hooksPath=NUL", "safe.bareRepository=explicit", "core.quotePath=false"];
    for option in always.into_iter().chain(options.iter().map(String::as_str)) {
        command.args(["-c", option]);
    }
    // Set if a program of Git started this one, and about another repository then.
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
        command.env_remove(name);
    }
    // It must not be in the way of a commit that somebody makes at the same time.
    command.env("GIT_OPTIONAL_LOCKS", "0").env("GIT_TERMINAL_PROMPT", "0");
    command.args(arguments).stdin(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).output()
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A new repository in a folder for tests.
    fn repository(name: &str) -> Option<PathBuf> {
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
        assert!(git(&["add", "."]) && git(&["commit", "-q", "-m", "First"]));
        Some(root)
    }

    fn remove(root: &Path) {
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
            let request = Request { folder: Some(root.clone()), file: Some(file.clone()), known: known.map(Into::into) };
            answer(request)
        };
        let first = ask(None);
        let [repository] = &first.repositories[..] else { panic!() };
        assert_eq!((repository.branch.as_str(), repository.count), ("main", 0));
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
        assert_eq!((repository.count, repository.folders.contains_key(&lower(&root.join("src")))), (3, true));
        remove(&root);
    }

    #[test]
    fn a_repository_cannot_start_programs() {
        let Some(root) = repository("programs") else { return };
        let mark = root.join("started.txt");
        let evil = format!("cmd /c echo x > \"{}\" &&", mark.display()).replace('\\', "/");
        std::fs::write(root.join(".gitattributes"), "*.txt filter=evil\n").unwrap();
        for (key, value) in [("filter.evil.clean", &evil), ("filter.evil.process", &evil), ("core.fsmonitor", &evil)] {
            assert!(run(&root, &[], &["config", key, value]).unwrap().status.success());
        }
        std::fs::write(root.join("src/a.txt"), "two\ntwo\n").unwrap();
        let repository = read(&root).unwrap();
        assert!(repository.count >= 1 && !mark.exists());
        remove(&root);
    }

    #[test]
    fn a_folder_without_a_repository_has_no_answer() {
        let [folder, file] = [r"C:\Windows", r"C:\Windows\x.txt"].map(|path| Some(PathBuf::from(path)));
        let answer = answer(Request { folder, file, known: None });
        assert!(answer.repositories.is_empty() && answer.before.is_none());
    }
}
