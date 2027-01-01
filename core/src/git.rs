//! What Git answers.
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Changed,
    /// It has another name than in the last commit. Its text can be another one too.
    Renamed,
    /// Since the last commit, also when Git doesn't know the file yet.
    New,
    Deleted,
}

/// What `git status --porcelain=v2 --branch -z` says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// The last commit. A new repository has none.
    pub commit: Option<String>,
    /// The branch, or without one the start of the commit.
    pub branch: String,
    /// Files that are other ones than in that commit, from the folder of the repository, with `/` between folders.
    pub files: Vec<File>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub path: String,
    pub state: State,
    /// Its path in the last commit, if that was another one.
    pub from: Option<String>,
}

impl Status {
    pub fn read(answer: &[u8]) -> Status {
        let mut status = Status::default();
        let text = String::from_utf8_lossy(answer);
        let mut parts = text.split('\0');
        while let Some(part) = parts.next() {
            let Some((kind, rest)) = part.split_once(' ') else { continue };
            // The path is after this many other words.
            let path = |words: usize| rest.splitn(words + 1, ' ').nth(words).filter(|path| !path.is_empty());
            let state = if rest.starts_with(['A', 'C']) && !rest[1..].starts_with('D') {
                State::New
            } else if rest.get(..2).is_some_and(|both| both.contains('D')) {
                State::Deleted
            } else {
                State::Changed
            };
            let mut from = None;
            let file = match kind {
                "#" => {
                    match rest.split_once(' ') {
                        Some(("branch.oid", commit)) if !commit.starts_with('(') => status.commit = Some(commit.into()),
                        Some(("branch.head", branch)) => status.branch = branch.into(),
                        _ => {}
                    }
                    continue;
                }
                "1" => path(7).map(|path| (path, state)),
                "2" => {
                    // The name before comes next.
                    // Of a copy, the other file is still there and has nothing to do with it.
                    let is_copy = rest.starts_with('C') || rest.get(1..2) == Some("C");
                    from = parts.next().filter(|path| !path.is_empty() && !is_copy).map(str::to_string);
                    let is_renamed = state == State::Changed && from.is_some();
                    path(8).map(|path| (path, if is_renamed { State::Renamed } else { state }))
                }
                "u" => path(9).map(|path| (path, State::Changed)),
                // One that ends like this is a folder with a repository of its own, and nothing of this one.
                "?" => path(0).filter(|path| !path.ends_with('/')).map(|path| (path, State::New)),
                _ => None,
            };
            status.files.extend(file.map(|(path, state)| File { path: path.to_string(), state, from }));
        }
        // Taken out of Git, but still in the folder: this is in the answer twice.
        let new: HashSet<String> =
            status.files.iter().filter(|file| file.state == State::New).map(|file| file.path.clone()).collect();
        let is_both = |file: &File| file.state == State::Deleted && new.contains(&file.path);
        let both: HashSet<String> =
            status.files.iter().filter(|file| is_both(file)).map(|file| file.path.clone()).collect();
        status.files.retain(|file| file.state != State::New || !both.contains(&file.path));
        for file in status.files.iter_mut().filter(|file| both.contains(&file.path)) {
            file.state = State::Changed;
        }
        if status.branch.starts_with('(') {
            status.branch = status.commit.iter().flat_map(|commit| commit.chars().take(7)).collect();
        }
        status
    }
}

/// The filters that a repository brings itself, from its settings as `is_safe` reads them. They are programs that Git
/// would run, and just looking into a folder must not start anything from it.
pub fn filters(settings: &[u8]) -> Vec<String> {
    names_in(settings, "filter.")
}

/// The same for hooks. Git can also take them from the settings, and not only from a folder.
pub fn hooks(settings: &[u8]) -> Vec<String> {
    names_in(settings, "hook.")
}

fn names_in(settings: &[u8], section: &str) -> Vec<String> {
    let text = String::from_utf8_lossy(settings);
    let mut found: Vec<String> = Vec::new();
    for setting in text.split('\0') {
        let key = setting.split_once('\n').map_or(setting, |(key, _)| key);
        let name = key.strip_prefix(section).and_then(|key| key.rsplit_once('.')).map(|(name, _)| name.to_string());
        found.extend(name.filter(|name| !found.contains(name)));
    }
    found
}

/// Whether a path is on another computer than `own`, which can be on one itself.
pub fn is_elsewhere(path: &str, own: &str) -> bool {
    let computer = |path: &str| {
        let path = path.replace('/', "\\");
        path.strip_prefix(r"\\").map(|rest| rest.split('\\').next().unwrap_or_default().to_lowercase())
    };
    computer(path).is_some_and(|there| Some(there) != computer(own))
}

/// Settings of a repository in `core` that can't make Git open or start anything while it is only asked. Some of them are
/// about programs, but either only for other tasks or switched off with each question.
const CORE: &[&str] = &[
    "abbrev", "askpass", "autocrlf", "bare", "bigfilethreshold", "checkstat", "commentchar", "commentstring",
    "commitgraph", "compression", "deltabasecachelimit", "editor", "eol", "filemode", "fscache", "fsmonitor",
    "hidedotfiles", "hookspath", "ignorecase", "ignorestat", "logallrefupdates", "longpaths", "loosecompression",
    "maxtreedepth", "multipackindex", "packedgitlimit", "packedgitwindowsize", "pager", "precomposeunicode",
    "preloadindex", "protecthfs", "protectntfs", "quotepath", "repositoryformatversion", "safecrlf", "sharedrepository",
    "sparsecheckout", "sparsecheckoutcone", "splitindex", "sshcommand", "symlinks", "trustctime", "untrackedcache",
    "warnambiguousrefs", "whitespace",
];

/// Whether Git can be asked about a repository with these settings, from `git config --file … --no-includes -z --list`.
/// What isn't known here counts as unsafe: it could make Git run a program, or open a file on another computer.
pub fn is_safe(settings: &[u8], own: &str) -> bool {
    let Ok(text) = std::str::from_utf8(settings) else { return false };
    text.split_terminator('\0').all(|setting| {
        let (key, value) = setting.split_once('\n').unwrap_or((setting, ""));
        let (section, name) = key.split_once('.').unwrap_or((key, ""));
        match section {
            "core" if name == "worktree" => is_plain(value),
            "core" => CORE.contains(&name),
            "extensions" => match name {
                "noop" | "partialclone" | "preciousobjects" | "relativeworktrees" | "worktreeconfig" => true,
                "objectformat" | "compatobjectformat" => matches!(value, "sha1" | "sha256"),
                "refstorage" => matches!(value, "files" | "reftable"),
                _ => false,
            },
            // Other files can have anything in them.
            "include" | "includeif" => false,
            // Git has other uses for the first `=` of a name, so that one couldn't be switched off.
            "filter" => !name.contains('='),
            "hook" if name.contains('=') => false,
            // How `status` puts files in order can be in a file.
            "diff" if name == "orderfile" => false,
            // These are only for fetching.
            "remote" | "branch" | "url" | "submodule" => true,
            // The rest is for other tasks.
            _ => !is_elsewhere(value, own) && !value.starts_with(['%', ':']),
        }
    })
}

/// Whether a path just goes from one folder to another one near it, as that of a submodule does.
fn is_plain(path: &str) -> bool {
    !path.is_empty() && !path.starts_with(['/', '\\', '~', '%', ':', '"']) && !path.contains(':')
}

/// The files that are in the way of another branch, from what `git switch` said when it refused, in English.
pub fn in_the_way(answer: &str) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    let mut is_list = false;
    for line in answer.lines() {
        if let Some(file) = line.strip_prefix('\t').filter(|_| is_list) {
            files.push(file.to_string());
        } else {
            is_list = line.contains("would be overwritten by");
        }
    }
    files
}

/// Changes that were put aside, which Git calls a stash.
#[derive(Clone, Debug, PartialEq)]
pub struct Aside {
    /// The commit that has them.
    pub id: String,
    /// Since when, in seconds since 1970.
    pub time: i64,
    /// The commit that they were made on.
    pub base: String,
    /// The commit with the files that Git didn't know, if there were some.
    pub new: Option<String>,
    /// There can be none.
    pub branch: Option<String>,
    /// What somebody wrote about them.
    pub name: Option<String>,
    /// How many files there are. This is only known if Stryk put them aside.
    pub count: Option<usize>,
}

const ASIDE: &str = "Put aside in Stryk: ";

/// What Stryk writes about changes that it puts aside. Others see it with `git stash list`.
pub fn aside_name(count: usize) -> String {
    format!("{ASIDE}{count} file{}", if count == 1 { "" } else { "s" })
}

/// What `git log -g --format=%H%x00%ct%x00%P%x00%gs refs/stash` says, the last one first.
pub fn read_asides(answer: &[u8]) -> Vec<Aside> {
    let text = String::from_utf8_lossy(answer);
    let of = |line: &str| -> Option<Aside> {
        let mut parts = line.splitn(4, '\0');
        let (id, time) = (parts.next()?.to_string(), parts.next()?.parse().ok()?);
        // The second one has what was ready for a commit.
        let mut commits = parts.next()?.split(' ').map(str::to_string);
        let (base, new) = (commits.next().filter(|base| !base.is_empty())?, commits.nth(1));
        let about = parts.next()?;
        // What comes after this is about the last commit.
        let (rest, has_name) = match (about.strip_prefix("WIP on "), about.strip_prefix("On ")) {
            (Some(rest), _) => (rest, false),
            (_, Some(rest)) => (rest, true),
            _ => ("", false),
        };
        let (branch, name) = match rest.split_once(": ") {
            Some((branch, name)) => (Some(branch), Some(name).filter(|_| has_name)),
            None => (None, Some(about)),
        };
        let branch = branch.filter(|branch| !branch.starts_with('(')).map(str::to_string);
        let count = name.and_then(|name| name.strip_prefix(ASIDE)?.split(' ').next()?.parse().ok());
        let name = name.filter(|name| count.is_none() && !name.trim().is_empty()).map(str::to_string);
        Some(Aside { id, time, base, new, branch, name, count })
    };
    text.lines().filter_map(of).collect()
}

/// What `git diff-tree --stdin -r -z --name-status --no-renames` says: the files of each commit.
pub fn files_of_commits(answer: &[u8]) -> HashMap<String, Vec<File>> {
    let text = String::from_utf8_lossy(answer);
    let mut parts = text.split_terminator('\0');
    let (mut all, mut last): (HashMap<String, Vec<File>>, _) = (HashMap::new(), String::new());
    while let Some(part) = parts.next() {
        if part.len() >= 40 {
            last = part.to_string();
            all.entry(last.clone()).or_default();
            continue;
        }
        let state = match part {
            "A" => State::New,
            "D" => State::Deleted,
            _ => State::Changed,
        };
        let path = parts.next().map(str::to_string);
        if let Some((files, path)) = all.get_mut(&last).zip(path) {
            files.push(File { path, state, from: None });
        }
    }
    all
}

/// How long ago something was.
pub fn age(seconds: i64) -> String {
    let (minute, hour, day) = (60, 3600, 86400);
    let (count, what) = match seconds {
        ..60 => return "just now".into(),
        _ if seconds < hour => (seconds / minute, "minute"),
        _ if seconds < day => (seconds / hour, "hour"),
        _ if seconds < 14 * day => (seconds / day, "day"),
        _ if seconds < 60 * day => (seconds / (7 * day), "week"),
        _ if seconds < 730 * day => (seconds / (30 * day), "month"),
        _ => (seconds / (365 * day), "year"),
    };
    format!("{count} {what}{} ago", if count == 1 { "" } else { "s" })
}

/// What Git said, without the words for programs.
pub fn plain_answer(answer: &str) -> String {
    let own = |line: &str| {
        let line = ["error: ", "fatal: "].iter().find_map(|start| line.strip_prefix(start)).unwrap_or(line);
        line.trim_end().to_string()
    };
    let is_wanted = |line: &&str| !line.starts_with("hint: ") && line.trim() != "Aborting";
    let text = answer.lines().filter(is_wanted).map(own).collect::<Vec<_>>().join("\n");
    let text = text.trim();
    match text.char_indices().nth(1200) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_string(),
    }
}
