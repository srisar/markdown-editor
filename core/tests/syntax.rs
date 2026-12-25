use mdcore::model::*;

const ALL: Syntax =
    Syntax { links: true, subscript: true, superscript: true, highlight: true, alerts: true, smart: true };
const NONE: Syntax =
    Syntax { links: false, subscript: false, superscript: false, highlight: false, alerts: false, smart: false };

fn rich(source: &str, syntax: Syntax) -> Rich {
    match parse_with(source, syntax).blocks.remove(0).kind {
        Kind::Paragraph(rich) | Kind::Heading { text: rich, .. } => rich,
        Kind::Table { mut rows, .. } => rows.remove(0).remove(0).rich,
        other => panic!("{other:?}"),
    }
}

/// The text, and the parts of it that have `style`.
fn styled(source: &str, syntax: Syntax, style: Style) -> (String, Vec<String>) {
    let rich = rich(source, syntax);
    let parts = rich.spans.iter().filter(|span| span.style.has(style));
    let parts = parts.map(|span| rich.text[span.range.clone()].to_string()).collect();
    (rich.text, parts)
}

fn is(text: &str, parts: &[&str]) -> (String, Vec<String>) {
    (text.into(), parts.iter().map(|part| part.to_string()).collect())
}

#[test]
fn the_usual_syntax_is_what_github_shows() {
    let usual = Syntax::default();
    assert_eq!(usual, Syntax { links: true, alerts: true, ..NONE });
    assert_eq!(parse("a ==b== https://x.org"), parse_with("a ==b== https://x.org", usual));
}

#[test]
fn web_addresses_become_links_only_when_wanted() {
    assert!(rich("see https://x.org", ALL).spans[0].link.is_some());
    assert!(rich("see https://x.org", NONE).spans.is_empty());
    // These are always links.
    assert!(rich("<https://x.org>", NONE).spans[0].link.is_some());
    assert!(rich("[x](https://x.org)", NONE).spans[0].link.is_some());
}

#[test]
fn subscript_and_superscript() {
    assert_eq!(styled("H~2~O", ALL, Style::SUB), is("H2O", &["2"]));
    assert_eq!(styled("x^2^", ALL, Style::SUP), is("x2", &["2"]));
    assert_eq!(styled("x^2^", NONE, Style::SUP), is("x^2^", &[]));
    assert_eq!(styled("H~2~O", NONE, Style::SUB).1, [""; 0]);
    assert_eq!(styled("a ~~b~~", ALL, Style::STRIKE), is("a b", &["b"]));
    assert_eq!(styled("a[^1]\n\n[^1]: b", ALL, Style::SUP), is("a1", &["1"]));
}

#[test]
fn subscript_and_superscript_work_anywhere_in_a_word() {
    let text = rich("CO~2~ and ~low~, E=mc^2^! 1^st^ ==x^2^== **y^n+1^**", ALL);
    assert_eq!(text.text, "CO2 and low, E=mc2! 1st x2 yn+1");
    let find = |style: Style| -> Vec<_> {
        text.spans.iter().filter(|span| span.style.has(style)).map(|span| &text.text[span.range.clone()]).collect()
    };
    assert_eq!((find(Style::SUB), find(Style::SUP)), (vec!["2", "low"], vec!["2", "st", "2", "n+1"]));
    assert_eq!((find(Style::MARK).concat(), find(Style::BOLD).concat()), ("x2".into(), "yn+1".into()));
    assert!(find(Style::STRIKE).is_empty());
}

#[test]
fn other_tildes_and_carets_stay() {
    let same = ["~5 to ~10", "2^10 and 2^12", "a ^ b ^ c", "a~~", "x^^y^^", "[^a][^b]", "https://x.org/~a/~b"];
    for text in same {
        let (sub, sup) = (styled(text, ALL, Style::SUB), styled(text, ALL, Style::SUP));
        assert_eq!((sub, sup), (is(text, &[]), is(text, &[])), "{text}");
    }
    assert_eq!(styled(r"H\~2~O", ALL, Style::SUB), is("H~2~O", &[]));
    assert_eq!(styled("`a^2^`", ALL, Style::SUP), is("a^2^", &[]));
    // One of them on its own.
    let only = Syntax { superscript: true, ..NONE };
    assert_eq!(styled("a ~b~ c^2^", only, Style::STRIKE), is("a b c2", &["b"]));
}

#[test]
fn highlight() {
    let mark = |source| styled(source, ALL, Style::MARK);
    assert_eq!(mark("a ==b c== d"), is("a b c d", &["b c"]));
    assert_eq!(mark("==a== and ==b=="), is("a and b", &["a", "b"]));
    assert_eq!(mark("# ==a=="), is("a", &["a"]));
    assert_eq!(mark("|==a==|\n|-|"), is("a", &["a"]));
    assert_eq!(mark("==é日==!"), is("é日!", &["é日"]));
    assert_eq!(styled("a ==b==", NONE, Style::MARK), is("a ==b==", &[]));
}

#[test]
fn highlight_keeps_other_styles_and_pictures_in_place() {
    let text = rich("**x** ==a **b** `c` ![p](q.png)== *y*", ALL);
    assert_eq!(text.text, format!("x a b c {IMAGE_CHAR} y"));
    let find = |style: Style| -> Vec<_> {
        text.spans.iter().filter(|span| span.style.has(style)).map(|span| &text.text[span.range.clone()]).collect()
    };
    assert_eq!(find(Style::MARK).concat(), format!("a b c {IMAGE_CHAR}"));
    assert_eq!((find(Style::BOLD), find(Style::CODE), find(Style::ITALIC)), (vec!["x", "b"], vec!["c"], vec!["y"]));
    assert!(text.text[text.images[0].at..].starts_with(IMAGE_CHAR));
}

#[test]
fn equal_signs_that_are_not_highlight_stay() {
    for text in ["a == b", "a == b == c", "a === b", "x==y", "== a==", "==a ==", "====", "===a==="] {
        assert_eq!(styled(text, ALL, Style::MARK), is(text, &[]), "{text}");
    }
    assert_eq!(styled("`==a==`", ALL, Style::MARK), is("==a==", &[]));
    assert_eq!(styled(r"\==a==", ALL, Style::MARK), is("==a==", &[]));
}

#[test]
fn the_html_mark_tag_always_highlights() {
    assert_eq!(styled("a <mark>b</mark>", NONE, Style::MARK), is("a b", &["b"]));
}

#[test]
fn alerts_are_plain_quotes_when_off() {
    assert!(matches!(parse_with("> [!NOTE]\n> a", ALL).blocks[0].kind, Kind::AlertTitle(Alert::Note)));
    let plain = parse_with("> [!NOTE]\n> a", NONE);
    assert_eq!(plain.blocks[0].containers, [Container::Quote(None)]);
    assert!(matches!(&plain.blocks[0].kind, Kind::Paragraph(text) if text.text == "[!NOTE] a"));
}

#[test]
fn smart_quotes_and_dashes() {
    assert_eq!(rich(r#""a" -- it's..."#, ALL).text, "“a” – it’s…");
    assert_eq!(rich(r#""a" -- it's..."#, NONE).text, r#""a" -- it's..."#);
    assert_eq!(rich("`a -- b`", ALL).text, "a -- b");
}

#[test]
fn smart_dashes_leave_web_addresses_alone() {
    let address = "https://x.org/a--b/it's...c";
    let text = rich(&format!("see {address} -- ok"), ALL);
    assert_eq!(text.text, format!("see {address} – ok"));
    assert_eq!(text.spans[0].link.as_deref(), Some(address));
    // What follows the address is ordinary text.
    assert_eq!(rich(r#""https://x.org/a"..."#, ALL).text, "“https://x.org/a”…");
}

#[test]
fn code_knows_its_line_numbers() {
    let source = format!("```\n{}```", "x\n".repeat(CODE_CHUNK_LINES * 2 + 5));
    let numbers: Vec<_> = parse(&source)
        .blocks
        .iter()
        .map(|block| match block.kind {
            Kind::Code { line, digits, .. } => (line, digits),
            _ => panic!(),
        })
        .collect();
    assert_eq!(numbers, [(1, 3), (CODE_CHUNK_LINES + 1, 3), (2 * CODE_CHUNK_LINES + 1, 3)]);
    assert!(matches!(parse("```\na\n```").blocks[0].kind, Kind::Code { line: 1, digits: 1, .. }));
}

#[test]
fn any_mix_of_marks_is_safe() {
    let pieces = [
        "==", "=", "^", "~", "~~", "*", "**", "`", "é", "x", " ", "\n", "\\", "![a](b)", "https://x.org/", "\"", "--", "|",
        "<mark>", "</mark>", "[", "](c)", "- ", "&amp;",
    ];
    let mut seed = 7u32;
    for _ in 0..20_000 {
        let mut source = String::new();
        for _ in 0..14 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            source += pieces[(seed >> 16) as usize % pieces.len()];
        }
        for block in parse_with(&source, ALL).blocks {
            let Kind::Paragraph(rich) = block.kind else { continue };
            let mut end = 0;
            for span in &rich.spans {
                assert!(span.range.start >= end && span.range.end > span.range.start, "{source:?}");
                assert!(rich.text.get(span.range.clone()).is_some(), "{source:?}");
                end = span.range.end;
            }
            for image in &rich.images {
                assert!(rich.text[image.at..].starts_with(mdcore::model::IMAGE_CHAR), "{source:?}");
            }
        }
    }
}

#[test]
fn a_long_paragraph_full_of_marks_is_fast() {
    let source = "a^2^ ==b== c~d~ https://x.org/a ".repeat(10_000);
    let start = std::time::Instant::now();
    assert_eq!(parse_with(&source, ALL).blocks.len(), 1);
    let time = start.elapsed();
    assert!(time.as_secs_f32() < 2.0, "{time:?}");
}
