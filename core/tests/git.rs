use mdcore::git::{State, Status, filters, in_the_way, is_elsewhere, is_safe, plain_answer};

#[test]
fn the_answer_of_git_is_read() {
    let answer = b"# branch.oid 1a2b\0# branch.head feature/wind\0# branch.upstream origin/x\0\
        1 .M N... 100644 100644 100644 aaa bbb src/city.rs\0\
        1 A. N... 000000 100644 100644 000 bbb src/new one.rs\0\
        2 R. N... 100644 100644 100644 aaa aaa R100 b/to.rs\0a/from.rs\0\
        1 .D N... 100644 100644 000000 aaa aaa gone.rs\0\
        u UU N... 100644 100644 100644 100644 aaa bbb ccc both.rs\0\
        2 C. N... 100644 100644 100644 aaa aaa C100 b/copy.rs\0a/still.rs\0\
        1 AD N... 000000 100644 000000 000 bbb passing.rs\0\
        ? notes/\xc3\xa4.md\0! target\0";
    let status = Status::read(answer);
    assert_eq!((status.commit.as_deref(), status.branch.as_str()), (Some("1a2b"), "feature/wind"));
    let files: Vec<_> = status.files.iter().map(|file| (file.path.as_str(), file.state)).collect();
    let want = [
        ("src/city.rs", State::Changed), ("src/new one.rs", State::New), ("b/to.rs", State::Changed),
        ("gone.rs", State::Deleted), ("both.rs", State::Changed), ("b/copy.rs", State::New),
        ("passing.rs", State::Deleted), ("notes/ä.md", State::New),
    ];
    assert_eq!(files, want);
    let from: Vec<_> = status.files.iter().filter_map(|file| file.from.as_deref()).collect();
    assert_eq!(from, ["a/from.rs"]);
}

#[test]
fn a_new_repository_and_one_without_a_branch() {
    let status = Status::read(b"# branch.oid (initial)\0# branch.head main\0");
    assert_eq!((status.commit, status.branch.as_str(), status.files.len()), (None, "main", 0));
    let status = Status::read(b"# branch.oid 1234567890abcdef\0# branch.head (detached)\0");
    assert_eq!(status.branch, "1234567");
    for odd in [&b""[..], b"\0", b"1", b"1 .M\0", b"2 R. a b c d e f g\0", b"# branch.oid\0?\0? \0u\0", b"\xff\xfe\0"] {
        assert!(Status::read(odd).files.is_empty());
    }
}

#[test]
fn only_what_a_repository_brings_is_switched_off() {
    let config = b"system\0filter.lfs.clean\0global\0filter.lfs.process\0local\0filter.evil.x.clean\0\
        local\0filter.evil.x.smudge\0worktree\0filter.other.process\0command\0filter.z.clean\0";
    assert_eq!(filters(config), ["evil.x", "other"]);
    assert_eq!(filters(b""), Vec::<String>::new());
}

#[test]
fn what_is_on_another_computer() {
    let here = r"D:\work";
    for path in ["//server/x", r"\\server\x", r"/\server", r"\\?\UNC\server\x"] {
        assert!(is_elsewhere(path, here), "{path}");
    }
    for path in ["", "x", "../x", "/x", r"C:\x", "https://example.com"] {
        assert!(!is_elsewhere(path, here), "{path}");
    }
    // A repository on a server can use the rest of that.
    assert!(!is_elsewhere("//Server/x", r"\\server\work") && is_elsewhere("//other/x", r"\\server\work"));
}

#[test]
fn only_known_settings_of_a_repository_are_safe() {
    let here = r"D:\work";
    let usual = "core.repositoryformatversion\n0\0core.bare\nfalse\0core.ignorecase\ntrue\0core.autocrlf\0\
        core.hookspath\n.husky\0core.worktree\n../../../lib\0extensions.worktreeconfig\ntrue\0\
        remote.origin.url\n//server/x\0user.name\nA\0filter.lfs.clean\ngit-lfs clean\0branch.a.b.merge\nx\0";
    assert!(is_safe(usual.as_bytes(), here) && is_safe(b"", here));
    for setting in [
        "core.excludesfile\nx", "core.attributesfile\n%(prefix)//server/x", "core.excludesfile\n:(optional)//server/x",
        "core.worktree\n//server/x", "core.worktree\nC:/x", "core.worktree\n~a/x", "core.worktree",
        "core.virtualfilesystem\nx", "core.alternaterefscommand\nx", "core.new\n1", "core",
        "include.path\nx", "includeif.gitdir:x.path\nx", "filter.a=b.clean\nx",
        "diff.orderfile\nx", "diff.x\n//server/x", "mailmap.file\n%(prefix)//server/x",
        "extensions.refstorage\nreftable://server/x", "extensions.new\n1",
    ] {
        assert!(!is_safe(format!("core.bare\nfalse\0{setting}\0").as_bytes(), here), "{setting}");
    }
    assert!(!is_safe(b"user.name\n\xff\0", here));
}

#[test]
fn why_another_branch_is_refused() {
    let answer = "error: Your local changes to the following files would be overwritten by checkout:\n\
        \ta.txt\n\tb/c d.txt\n\
        Please commit your changes or stash them before you switch branches.\n\
        error: The following untracked working tree files would be overwritten by checkout:\n\tnew.txt\n\
        Please move or remove them before you switch branches.\nAborting\n";
    assert_eq!(in_the_way(answer), ["a.txt", "b/c d.txt", "new.txt"]);
    assert!(in_the_way("fatal: invalid reference: x\n\ty\n").is_empty());
    let answer = "fatal: a branch named 'x' already exists\nhint: more\nAborting\n";
    assert_eq!(plain_answer(answer), "a branch named 'x' already exists");
    assert_eq!(plain_answer(&"é".repeat(5000)).chars().count(), 1201);
}
