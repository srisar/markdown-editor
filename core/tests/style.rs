use mdcore::style::{Tok::*, *};

fn show(line: &str, state: State) -> Vec<(&str, Tok)> {
    let mut at = 0;
    let out = style_line(line, state).0;
    let v = out.iter().map(|&(n, t)| { at += n; (&line[at - n..at], t) }).collect();
    assert_eq!(at, line.len(), "styles must cover the line");
    v
}
fn one(line: &str) -> Vec<(&str, Tok)> {
    show(line, State::NORMAL)
}
/// The style of each whole line of a document, taken from its first character.
fn first_styles(doc: &str) -> Vec<Tok> {
    let mut state = State::START;
    doc.lines().map(|l| { let (s, n) = style_line(l, state); state = n; s.first().map_or(Text, |x| x.1) }).collect()
}

#[test]
fn headings_need_a_space() {
    assert_eq!(one("## Hi"), vec![("## ", Mark), ("Hi", Heading)]);
    assert_eq!(one("#tag"), vec![("#tag", Text)]);
}

#[test]
fn emphasis() {
    assert_eq!(
        one("a **b** *c* ***d*** ~~e~~"),
        vec![
            ("a ", Text), ("**", Mark), ("b", Bold), ("**", Mark), (" ", Text),
            ("*", Mark), ("c", Italic), ("*", Mark), (" ", Text),
            ("***", Mark), ("d", BoldItalic), ("***", Mark), (" ", Text),
            ("~~", Mark), ("e", Strike), ("~~", Mark),
        ]
    );
}

#[test]
fn things_that_only_look_like_emphasis() {
    for line in ["2 * 3 * 4", "snake_case_name", "a ** b", r"\*no\*", "lonely *star"] {
        assert_eq!(one(line), vec![(line, Text)], "{line}");
    }
}

#[test]
fn code_hides_other_syntax() {
    assert_eq!(one("`a*b*` c"), vec![("`a*b*`", Code), (" c", Text)]);
    assert_eq!(one("``a`b``"), vec![("``a`b``", Code)]);
    assert_eq!(one("`open"), vec![("`open", Text)]);
}

#[test]
fn links_and_images() {
    assert_eq!(one("[a](b) c"), vec![("[", Mark), ("a", Link), ("](", Mark), ("b", Url), (")", Mark), (" c", Text)]);
    assert_eq!(one("![a](b)"), vec![("![", Mark), ("a", Link), ("](", Mark), ("b", Url), (")", Mark)]);
    assert_eq!(one("see https://x.y ok"), vec![("see ", Text), ("https://x.y", Url), (" ok", Text)]);
    assert_eq!(one("[ ] not"), vec![("[ ] not", Text)]);
}

#[test]
fn list_and_quote_prefixes() {
    assert_eq!(one("  - [x] a"), vec![("  ", Text), ("- [x] ", Bullet), ("a", Text)]);
    assert_eq!(one("12. a"), vec![("12. ", Bullet), ("a", Text)]);
    assert_eq!(one("> *a*"), vec![("> *", Mark), ("a", Italic), ("*", Mark)]);
    assert_eq!(one("---"), vec![("---", Mark)]);
}

#[test]
fn html_is_marked() {
    assert_eq!(one("a <b>c</b>"), vec![("a ", Text), ("<b>", Html), ("c", Text), ("</b>", Html)]);
    assert_eq!(one("1 < 2 > 0"), vec![("1 < 2 > 0", Text)]);
}

#[test]
fn fences_span_lines_and_close_only_on_a_matching_fence() {
    assert_eq!(
        first_styles("````js\n# x\n```\n~~~~\n````\n# y"),
        vec![Code, Code, Code, Code, Code, Mark]
    );
}

#[test]
fn front_matter_only_at_the_top() {
    assert_eq!(first_styles("---\n# a\n---\n# b"), vec![Html, Html, Html, Mark]);
    assert_eq!(first_styles("x\n---\n# a"), vec![Text, Mark, Mark]);
}

#[test]
fn html_comments_span_lines() {
    assert_eq!(first_styles("<!-- a\n# b\nc -->\n# d"), vec![Html, Html, Html, Mark]);
}

#[test]
fn non_ascii_text_is_never_split() {
    for line in ["*é😀*", "é_ñ_", "[ü](ö)", "`😀`", "> 😀", "héé**"] {
        let mut at = 0;
        for (n, _) in style_line(line, State::NORMAL).0 {
            at += n;
            assert!(line.is_char_boundary(at), "{line} split at {at}");
        }
        assert_eq!(at, line.len());
    }
}

#[test]
fn long_lines_of_unclosed_marks_do_not_freeze_the_editor() {
    for unit in ["*a **b ", "[", "[a](", "_a __b ", "<a ", "~~é ", "`a ``b "] {
        let line = unit.repeat(100_000 / unit.len());
        let start = std::time::Instant::now();
        let (toks, _) = style_line(&line, State::NORMAL);
        let took = start.elapsed();
        assert_eq!(toks.iter().map(|(len, _)| len).sum::<usize>(), line.len());
        assert!(took.as_secs_f32() < 2.0, "{unit:?} took {took:?}");
    }
}

#[test]
fn the_state_tells_when_a_code_block_is_open() {
    let after = |line, state| style_line(line, state).1;
    let open = after("```rust", State::NORMAL);
    assert!(open.in_code() && after("text", open).in_code());
    assert!(!after("```", open).in_code());
    assert!(!after("---", State::START).in_code() && !after("<!-- a", State::NORMAL).in_code());
}
