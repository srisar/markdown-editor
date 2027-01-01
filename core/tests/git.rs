use mdcore::git::{
    Aside, State, Status, age, aside_name, files_of_commits, filters, hooks, in_the_way, is_elsewhere, is_safe,
    plain_answer,
    read_asides,
};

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
        ("src/city.rs", State::Changed), ("src/new one.rs", State::New), ("b/to.rs", State::Renamed),
        ("gone.rs", State::Deleted), ("both.rs", State::Changed), ("b/copy.rs", State::New),
        ("passing.rs", State::Deleted), ("notes/ä.md", State::New),
    ];
    assert_eq!(files, want);
    // One that is gone again after that isn't there under any name.
    let gone = Status::read(b"2 RD N... 100644 100644 000000 aaa aaa R100 b.rs\0a.rs\0");
    assert_eq!(gone.files[0].state, State::Deleted);
    let edited = Status::read(b"2 RM N... 100644 100644 100644 aaa bbb R90 b.rs\0a.rs\0");
    assert_eq!(edited.files[0].state, State::Renamed);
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
    let settings = b"core.bare\nfalse\0filter.evil.x.clean\nrun\nmore\0filter.evil.x.smudge\0user.filter.a.b\nx\0\
        filter.other.process\nx\0";
    assert_eq!(filters(settings), ["evil.x", "other"]);
    assert_eq!(filters(b""), Vec::<String>::new());
    let settings = b"hook.own.event\npost-index-change\0hook.own.command\nrun\0hook.a.b.command\nx\0hooks.x\ny\0";
    assert_eq!(hooks(settings), ["own", "a.b"]);
    // Git has other uses for the first `=` of a name, so that one couldn't be switched off.
    assert!(is_safe(settings, "C:\\x") && !is_safe(b"hook.a=b.command\nrun\0", "C:\\x"));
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

#[test]
fn what_was_put_aside() {
    let answer = format!(
        "a1\0100\0b1 i1 n1\0On feature/x: {}\na2\090\0b2 i2\0WIP on main: c5cae6b On it: now\n\
         a3\080\0b3 i3\0On (no branch): draft: one\na4\070\0b4 i4\0from a script\nbroken\n",
        aside_name(8)
    );
    let all = read_asides(answer.as_bytes());
    let of = |index: usize| {
        let Aside { id, time, base, new, branch, name, count } = &all[index];
        (id.as_str(), *time, base.as_str(), new.as_deref(), branch.as_deref(), name.as_deref(), *count)
    };
    assert_eq!(all.len(), 4);
    assert_eq!(of(0), ("a1", 100, "b1", Some("n1"), Some("feature/x"), None, Some(8)));
    assert_eq!(of(1), ("a2", 90, "b2", None, Some("main"), None, None));
    assert_eq!(of(2), ("a3", 80, "b3", None, None, Some("draft: one"), None));
    assert_eq!(of(3), ("a4", 70, "b4", None, None, Some("from a script"), None));
    assert_eq!(aside_name(1), "Put aside in Stryk: 1 file");
    assert_eq!(read_asides(format!("a\01\0b i\0On m: {}\n", aside_name(1)).as_bytes())[0].count, Some(1));
}

#[test]
fn the_files_that_were_put_aside() {
    let (a, b, c) = ("a".repeat(40), "b".repeat(64), "c".repeat(40));
    let answer = format!("{a}\0M\0src/a.txt\0D\0gone.txt\0{b}\0A\0new é.txt\0T\0M\0{c}\0");
    let all = files_of_commits(answer.as_bytes());
    let of = |id: &str| -> Vec<(&str, State)> { all[id].iter().map(|file| (&*file.path, file.state)).collect() };
    assert_eq!(of(&a), [("src/a.txt", State::Changed), ("gone.txt", State::Deleted)]);
    assert_eq!(of(&b), [("new é.txt", State::New), ("M", State::Changed)]);
    assert_eq!((of(&c), all.len()), (Vec::new(), 3));
}

#[test]
fn how_long_ago() {
    let (minute, hour, day) = (60, 3600, 86400);
    for (seconds, text) in [
        (-5, "just now"), (59, "just now"), (minute, "1 minute ago"), (59 * minute, "59 minutes ago"),
        (hour, "1 hour ago"), (23 * hour, "23 hours ago"), (day, "1 day ago"), (13 * day, "13 days ago"),
        (14 * day, "2 weeks ago"), (59 * day, "8 weeks ago"), (60 * day, "2 months ago"),
        (700 * day, "23 months ago"), (731 * day, "2 years ago"),
    ] {
        assert_eq!(age(seconds), text, "{seconds}");
    }
}
