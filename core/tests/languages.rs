use std::collections::HashSet;
use std::path::Path;

use mdcore::languages::{
    Kind, LANGUAGES, Look, MOST_COLOURED, kind_by_name, kind_of, look, named, search_words, without_added,
};

fn kind(name: &str, text: &str) -> &'static str {
    match kind_of(Path::new(name), text) {
        Kind::Markdown => "Markdown",
        Kind::Plain => "Plain text",
        Kind::Code(language) => language.name,
    }
}

#[test]
fn goes_by_the_end_of_the_name() {
    for (name, want) in [
        ("a.rs", "Rust"), ("a.py", "Python"), (r"C:\x.y\A.PY", "Python"), ("a.c", "C"), ("a.h", "C++"), ("a.cpp", "C++"),
        ("a.cs", "C#"), ("a.js", "JavaScript"), ("a.tsx", "TypeScript"), ("a.html", "HTML"), ("a.css", "CSS"),
        ("a.json", "JSON"), ("a.yml", "YAML"), ("a.sql", "SQL"), ("a.go", "Go"), ("a.php", "PHP"), ("a.ps1", "PowerShell"),
        ("a.sh", "Shell"), ("a.bat", "Batch"), ("a.csproj", "XML"), ("a.ini", "INI"), ("a.min.js", "JavaScript"),
        ("a.md", "Markdown"), ("a.MARKDOWN", "Markdown"), ("a.txt", "Plain text"), ("a.log", "Plain text"),
        ("a.xyz", "Plain text"), ("a", "Plain text"), ("rs", "Plain text"), ("", "Plain text"),
    ] {
        assert_eq!(kind(name, ""), want, "{name}");
    }
}

#[test]
fn goes_by_whole_names() {
    for (name, want) in [
        ("Makefile", "Makefile"), ("makefile", "Makefile"), (r"C:\a\Dockerfile", "Dockerfile"), ("Gemfile", "Ruby"),
        ("CMakeLists.txt", "CMake"), (".gitconfig", "INI"), (".bashrc", "Shell"), ("Cargo.lock", "TOML"),
        (".gitignore", "Plain text"),
    ] {
        assert_eq!(kind(name, ""), want, "{name}");
    }
}

#[test]
fn goes_by_the_first_line_when_the_name_says_nothing() {
    for (text, want) in [
        ("#!/bin/bash\necho", "Shell"), ("#!/bin/sh", "Shell"), ("#!/usr/bin/env python3\r\n", "Python"),
        ("#! /usr/bin/python3.12 -u\n", "Python"), ("#!/usr/bin/env -S node --x\n", "JavaScript"),
        ("#!/usr/bin/perl -w\n", "Perl"), ("\u{FEFF}#!/bin/bash\n", "Shell"), ("<?xml version=\"1.0\"?>", "XML"),
        ("<!DOCTYPE html>\n", "HTML"), ("<!doctype HTML>\r\n", "HTML"), ("<html lang=\"en\">", "HTML"),
        ("<?php\n", "PHP"), ("#!/bin/unknown\n", "Plain text"), ("#!\n", "Plain text"), ("#!/usr/bin/env\n", "Plain text"),
        ("\n#!/bin/bash", "Plain text"), ("bash", "Plain text"), ("", "Plain text"),
    ] {
        assert_eq!(kind("run", text), want, "{text}");
        assert_eq!(kind("run.unknown", text), want, "{text}");
    }
    assert_eq!(kind("notes.txt", "#!/bin/bash\n"), "Plain text");
    assert_eq!(kind("notes.md", "#!/bin/bash\n"), "Markdown");
    assert_eq!(kind("a.py", "#!/bin/bash\n"), "Python");
}

#[test]
fn some_names_say_nothing() {
    let known = |name: &str| kind_by_name(Path::new(name)).is_some();
    assert!(known("a.txt") && known("a.md") && known("a.rs") && known("Makefile"));
    assert!(!known("a.bak") && !known("a") && !known(""));
}

#[test]
fn very_big_files_are_plain() {
    let text = " ".repeat(MOST_COLOURED + 1);
    assert_eq!(kind("a.rs", &text), "Plain text");
    assert_eq!(kind("a.rs", &text[1..]), "Rust");
    assert_eq!(kind("a.md", &text), "Markdown");
}

#[test]
fn every_name_belongs_to_one_language() {
    let (mut ends, mut names, mut programs) = (HashSet::new(), HashSet::new(), HashSet::new());
    for language in LANGUAGES {
        for end in language.ends {
            assert!(ends.insert(*end), "{end} twice");
            assert_eq!(*end, end.to_lowercase());
        }
        for name in language.names {
            assert!(names.insert(*name), "{name} twice");
            assert_eq!(*name, name.to_lowercase());
        }
        for program in language.programs {
            assert!(programs.insert(*program), "{program} twice");
        }
        assert!(!language.ends.is_empty() || !language.names.is_empty(), "{}", language.name);
        assert!(std::ptr::eq(named(language.name).unwrap(), language));
    }
    assert!(named("Nothing").is_none());
    let sorted = LANGUAGES.windows(2).all(|pair| pair[0].name.to_lowercase() < pair[1].name.to_lowercase());
    assert!(sorted, "the list is shown in this order");
    assert!((40..=60).contains(&LANGUAGES.len()), "{}", LANGUAGES.len());
}

#[test]
fn keywords_are_single_words_once() {
    for language in LANGUAGES {
        for (_, words) in language.words {
            let all: Vec<_> = words.split_whitespace().collect();
            let once: HashSet<_> = all.iter().collect();
            let twice: Vec<_> = once.iter().filter(|word| all.iter().filter(|other| other == *word).count() > 1).collect();
            assert!(twice.is_empty(), "{}: {twice:?}", language.name);
        }
    }
}

#[test]
fn a_search_finds_endings_too() {
    let words = search_words(named("Python").unwrap());
    assert!(words.starts_with("Python ") && words.split(' ').any(|word| word == "py"), "{words}");
    assert!(search_words(named("C#").unwrap()).split(' ').any(|word| word == "cs"));
    assert!(search_words(named("Shell").unwrap()).split(' ').any(|word| word == "bash"));
}

#[test]
fn styles_have_a_look() {
    assert_eq!(look("rust", 6), Look::Keyword);
    assert_eq!(look("rust", 14), Look::Str);
    assert_eq!(look("rust", 2), Look::Comment);
    assert_eq!(look("rust", 17), Look::Text);
    assert_eq!(look("cpp", 9), Look::Special);
    assert_eq!(look("hypertext", 1), Look::Name);
    assert_eq!(look("hypertext", 43), Look::Comment);
    assert_eq!(look("yaml", 2), Look::Name);
    assert_eq!(look("diff", 5), Look::Bad);
    assert_eq!(look("no such lexer", 5), Look::Text);
    for language in LANGUAGES {
        assert!((0..=127).any(|style| look(language.lexer, style) == Look::Comment), "{}", language.name);
        // These belong to Scintilla.
        assert!((32..=39).all(|style| look(language.lexer, style) == Look::Text), "{}", language.name);
    }
}

#[test]
fn json_for_people_is_javascript() {
    assert!(kind_by_name(Path::new("a.json5")) == named("JavaScript").map(Kind::Code));
    assert!(kind_by_name(Path::new("a.json")) == named("JSON").map(Kind::Code));
}

#[test]
fn some_languages_have_no_colours_with_huge_lines() {
    let text = format!("a\n{}\n", "(".repeat(30_000));
    for (name, is_plain) in [("a.bat", true), ("a.pl", true), ("a.js", false)] {
        assert_eq!(kind_of(Path::new(name), &text) == Kind::Plain, is_plain, "{name}");
        assert!(kind_of(Path::new(name), "a\nb\n") != Kind::Plain);
    }
}

#[test]
fn a_makefile_loses_the_ending_it_was_given() {
    let without = |name, ending| without_added(Path::new(name), ending);
    assert_eq!(without("C:/a/Makefile.txt", "txt"), Some("C:/a/Makefile".into()));
    assert_eq!(without("dockerfile.md", "md"), Some("dockerfile".into()));
    assert_eq!(without("Makefile.txt", "md"), None);
    assert_eq!((without("notes.txt", "txt"), without("Makefile", "txt")), (None, None));
}
