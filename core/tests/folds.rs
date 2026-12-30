use mdcore::folds::end;

/// What is shown of the last line of a block that is folded.
fn shown<'a>(header: &str, last: &'a str) -> &'a str {
    &last[end(header, last)]
}

#[test]
fn brackets_that_close_the_block_are_shown() {
    for (header, last, want) in [
        (".logo {", "}", "}"),
        ("    if x {\n", "    }\r\n", "}"),
        ("call(function () {", "});", "});"),
        ("(function () {", "})();", "})();"),
        ("\"a\": [", "],", "],"),
        ("a = {", "} // the end of a", "}"),
        ("f(", ")", ")"),
        ("/*", " */", "*/"),
        ("<!--", "-->", "-->"),
        ("  <div class=\"a\">", "  </div>", "</div>"),
        ("<p>", "</p><p>more", "</p>"),
        ("<a", "</a", "</a"),
    ] {
        assert_eq!(shown(header, last), want, "{last:?}");
    }
}

#[test]
fn words_that_end_a_block_are_shown() {
    for (header, last, want) in [
        ("function f()", "end", "end"),
        ("  def f", "  end", "end"),
        ("begin", "END;", "END;"),
        ("if a; then", "fi", "fi"),
        ("for a in b; do", "done < list", "done"),
        ("case a in", "esac", "esac"),
        ("#if A", "#endif // A", "#endif"),
        ("Sub A()", "End Sub", "End"),
    ] {
        assert_eq!(shown(header, last), want, "{last:?}");
    }
}

#[test]
fn a_line_that_is_only_the_last_one_is_not_shown() {
    for (header, last) in [
        ("def f():", "    return 1"),
        ("def f():", "    end"),
        // These close something inside of the block.
        ("def f():", "    }"),
        ("<ul>", "  </li>"),
        ("a:", "  end: 2"),
        ("[a]", "end=1"),
        ("[a]", "end = 1"),
        ("[a]", "endpoint=1"),
        ("// one", "// two"),
        ("a", ""),
        ("a", "  "),
        ("a", "é"),
    ] {
        assert_eq!(shown(header, last), "", "{last:?}");
    }
}

#[test]
fn a_cut_line_does_no_harm() {
    assert_eq!(shown("a", "</é"), "</é");
    assert_eq!(shown("", "}é"), "}");
}
