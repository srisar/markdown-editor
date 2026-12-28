use mdcore::comments::{Edit, Marks, is_in_style, marks, toggle};
use mdcore::languages::{LANGUAGES, named};

const SLASHES: Marks = Marks::Line("//");
const PAIR: Marks = Marks::Around("<!--", "-->");

fn apply(text: &str, marks: Marks) -> Option<String> {
    let mut text = text.to_string();
    // From the last to the first, as the editor does it.
    for Edit { at, remove, insert } in toggle(&text, marks)?.into_iter().rev() {
        text.replace_range(at..at + remove, &insert);
    }
    Some(text)
}

/// Checks that it makes comments, and turns them back.
fn both(text: &str, marks: Marks, want: &str) {
    assert_eq!(apply(text, marks).as_deref(), Some(want));
    assert_eq!(apply(want, marks).as_deref(), Some(text));
}

#[test]
fn marks_lines() {
    both("let a;", SLASHES, "// let a;");
    both("  a\r\n    b\r\n", SLASHES, "  // a\r\n  //   b\r\n");
    both("\ta\n\t\tb", SLASHES, "\t// a\n\t// \tb");
    both("a\n\nb", SLASHES, "// a\n\n// b");
    both("  ü\n é", SLASHES, " //  ü\n // é");
}

#[test]
fn removes_marks_as_others_write_them() {
    for (text, want) in [("//a", "a"), ("  //  a", "   a"), ("//", ""), ("// a // b", "a // b"), ("//a\n\n  // b", "a\n\n  b")] {
        assert_eq!(apply(text, SLASHES).as_deref(), Some(want), "{text}");
    }
    let rem = Marks::Line("rem");
    assert_eq!(apply("REM echo", rem).as_deref(), Some("echo"));
    assert_eq!(apply("remove a", rem).as_deref(), Some("rem remove a"));
    assert_eq!(apply("rem", rem).as_deref(), Some(""));
}

#[test]
fn some_without_a_mark_all_get_one() {
    assert_eq!(apply("// a\nb", SLASHES).as_deref(), Some("// // a\n// b"));
    assert_eq!(apply("\ta\n  b", SLASHES).as_deref(), Some("// \ta\n//   b"));
}

#[test]
fn old_line_ends_and_wide_spaces() {
    both("a\r  b\r\rc", SLASHES, "// a\r//   b\r\r// c");
    // These two spaces begin with the same byte.
    both("\u{2002}a\n\u{2003}b", SLASHES, "// \u{2002}a\n// \u{2003}b");
}

#[test]
fn finds_the_styles_of_a_page() {
    for (before, want) in [
        ("<p>", false),
        ("<style>\n", true),
        ("<STYLE media=\"print\">a{}", true),
        ("<style>a{}</style>\n", false),
        ("<style>a{}</style><Style>b > c", true),
        ("<style", false),
        ("<styled>", false),
        ("é<", false),
        ("", false),
    ] {
        assert_eq!(is_in_style(before), want, "{before}");
    }
}

#[test]
fn an_empty_line_gets_a_mark_to_write_after() {
    assert_eq!(apply("", SLASHES).as_deref(), Some("// "));
    assert_eq!(apply("  ", SLASHES).as_deref(), Some("  // "));
    assert_eq!(apply("\n\n", SLASHES).as_deref(), Some("// \n\n"));
    assert_eq!(apply("  \r\n", PAIR).as_deref(), Some("  <!--  -->\r\n"));
}

#[test]
fn marks_around() {
    both("<b>", PAIR, "<!-- <b> -->");
    both("  <b>\n    c\n  </b>\n", PAIR, "  <!-- <b>\n    c\n  </b> -->\n");
    assert_eq!(apply("<!--a-->", PAIR).as_deref(), Some("a"));
    assert_eq!(apply("<!---->", PAIR).as_deref(), Some(""));
    assert_eq!(apply("<!--  -->", PAIR).as_deref(), Some(""));
    assert_eq!(apply("/* a */ ", Marks::Around("/*", "*/")).as_deref(), Some("a "));
    // One can't be inside of another.
    for text in ["a <!-- b --> c", "<!-- a --> <!-- b -->", "a -->", "<!-- a", "<!-->"] {
        assert_eq!(apply(text, PAIR), None, "{text}");
    }
}

#[test]
fn every_language_but_one_has_marks() {
    for language in LANGUAGES {
        assert_eq!(marks(language, "", 0).is_none(), language.name == "Diff", "{}", language.name);
    }
    let of = |name: &str, end: &str, style| marks(named(name).unwrap(), end, style);
    assert_eq!(of("Rust", "rs", 0), Some(SLASHES));
    assert_eq!(of("Python", "py", 0), Some(Marks::Line("#")));
    assert_eq!(of("CSS", "css", 0), Some(Marks::Around("/*", "*/")));
    assert_eq!(of("SCSS", "scss", 0), Some(SLASHES));
    assert_eq!(of("INI", "ini", 0), Some(Marks::Line(";")));
    assert_eq!(of("INI", "properties", 0), Some(Marks::Line("#")));
    // Scripts in a page have marks of their own.
    assert_eq!(of("HTML", "html", 0), Some(PAIR));
    assert_eq!(of("HTML", "html", 47), Some(SLASHES));
    assert_eq!(of("PHP", "php", 121), Some(SLASHES));
}
