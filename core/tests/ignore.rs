use std::path::Path;

use mdcore::ignore::Ignored;

/// Whether a path below the folder with these rules is ignored. A folder ends with a slash.
fn is_ignored(rules: &str, path: &str) -> bool {
    let ignored = Ignored::default().with(Path::new("C:/a"), rules);
    ignored.has(&Path::new("C:/a").join(path.trim_end_matches('/')), path.ends_with('/'))
}

fn check(rules: &str, ignored: &[&str], others: &[&str]) {
    for path in ignored {
        assert!(is_ignored(rules, path), "{rules:?} ignores {path}");
    }
    for path in others {
        assert!(!is_ignored(rules, path), "{rules:?} doesn't ignore {path}");
    }
}

#[test]
fn a_name_is_ignored_in_all_folders() {
    check("target\n", &["target", "target/", "src/target"], &["targets", "src/my_target", "tar"]);
    check("Target", &["target/"], &[]);
    check("caf\u{E9}", &["CAF\u{C9}"], &["cafe"]);
}

#[test]
fn a_slash_at_the_end_is_for_folders() {
    check("out/", &["out/", "deep/out/"], &["out", "deep/out"]);
}

#[test]
fn another_slash_ties_it_to_the_folder_of_the_rules() {
    check("/dist", &["dist"], &["src/dist"]);
    check("docs/build", &["docs/build"], &["src/docs/build", "build"]);
}

#[test]
fn stars_are_for_parts_of_a_name() {
    check("*.log", &["a.log", ".log", "logs/b.LOG"], &["a.log.txt", "log"]);
    check("a*b?c", &["abxc", "axxbxbyc"], &["abc", "ab"]);
    check("src/*.rs", &["src/a.rs"], &["src/deep/a.rs"]);
}

#[test]
fn two_stars_are_for_folders() {
    check("**/temp", &["temp", "a/temp", "a/b/temp"], &["a/temps"]);
    check("a/**/z", &["a/z", "a/b/z", "a/b/c/z"], &["z", "b/a/z"]);
    check("a/**", &["a/b", "a/b/c"], &["a/", "b/a/c"]);
    check("a/**/b/**/c", &["a/b/c", "a/x/b/y/b/c"], &["a/c", "a/b"]);
}

#[test]
fn letters_in_brackets() {
    check("[ab]x", &["ax", "Bx"], &["cx", "abx"]);
    check("v[0-9]", &["v3"], &["va", "v"]);
    check("v[!0-9]", &["va"], &["v3"]);
    check("v[^0-9]", &["va"], &["v3"]);
    check("[]-]", &["]", "-"], &["a"]);
    check("[ab", &[], &["a", "[ab"]);
    check("a.[[:digit:]_]", &["a.1", "a._"], &["a.x", "a.]"]);
    check("a.[![:alpha:]]", &["a.1"], &["a.x"]);
    check("a.[[:nothing:]]", &[], &["a.n", "a.:"]);
}

#[test]
fn the_last_rule_that_fits_counts() {
    check("*.txt\n!keep.txt", &["a.txt"], &["keep.txt"]);
    check("!keep.txt\n*.txt", &["keep.txt"], &[]);
}

#[test]
fn what_is_no_rule() {
    check("\u{FEFF}one\r\n\r\n# two\r\nthree  \r\n/\n!\n", &["one", "three"], &["# two", "two", "a"]);
    check("\\#a\n\\!b\nc\\ \nd\\*", &["#a", "!b", "c ", "d*"], &["c", "dx"]);
    check("a\\", &[], &["a", "a\\"]);
}

#[test]
fn rules_further_down_come_first() {
    let (top, below) = (Path::new("C:/a"), Path::new("C:/a/b"));
    let ignored = Ignored::default().with(top, "*.txt\n/b/c").with(below, "!keep.txt\n/only");
    assert!(ignored.has(Path::new("C:/a/b/x.txt"), false));
    assert!(!ignored.has(Path::new("C:/a/b/keep.txt"), false));
    assert!(ignored.has(Path::new("C:/a/b/c"), true));
    assert!(ignored.has(Path::new("C:/a/b/only"), false));
    assert!(!ignored.has(Path::new("C:/a/b/d/only"), false));
    assert!(!Ignored::default().has(Path::new("C:/a/b/x.txt"), false));
}

#[test]
fn there_is_an_end_to_the_rules() {
    // A folder from somebody else can have as many as it likes.
    let many = "a\n".repeat(40_000);
    let mut ignored = Ignored::default().with(Path::new("C:/a"), "own.txt").with(Path::new("C:/a"), &many);
    assert!(!ignored.has(Path::new("C:/a/a"), false) && ignored.has(Path::new("C:/a/own.txt"), false));
    let mut folder = std::path::PathBuf::from("C:/a");
    for _ in 0..200_000 {
        ignored = ignored.with(&folder, "!*");
        if folder.as_os_str().len() < 300 {
            folder.push("x");
        }
    }
    drop(ignored);
}

#[test]
fn no_rule_takes_long() {
    let rule = "*a".repeat(200) + "b";
    let name = "a".repeat(250);
    let folders = "**/x/".repeat(60) + "y";
    let path = "x/".repeat(120) + "z";
    let start = std::time::Instant::now();
    for _ in 0..20 {
        check(&rule, &[], &[&name]);
        check(&folders, &[], &[&path]);
    }
    assert!(start.elapsed().as_millis() < 2000);
}
