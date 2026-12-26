//! Where the text of paragraphs, headings and items comes from, and the line with the caret.
use mdcore::model::*;

const ALL: Syntax =
    Syntax { links: true, subscript: true, superscript: true, highlight: true, alerts: true, smart: true };

fn rich(block: &Block) -> &Rich {
    match &block.kind {
        Kind::Paragraph(rich) | Kind::Heading { text: rich, .. } => rich,
        other => panic!("{other:?}"),
    }
}

/// Text and source of the pieces of each block with text.
fn pieces(source: &str) -> Vec<Vec<(String, String)>> {
    let blocks = parse_with(source, ALL).blocks;
    let of = |block: &Block| {
        let rich = rich(block);
        let part = |piece: &Piece| {
            let src = block.src.start + piece.src.start..block.src.start + piece.src.end;
            (rich.text[piece.text.clone()].to_string(), source[src].to_string())
        };
        rich.pieces.iter().map(part).collect()
    };
    blocks.iter().map(of).collect()
}

fn is(parts: &[(&str, &str)]) -> Vec<(String, String)> {
    parts.iter().map(|(text, src)| (text.to_string(), src.to_string())).collect()
}

#[test]
fn all_text_has_a_place() {
    assert_eq!(pieces("a **b** c\n"), [is(&[("a ", "a "), ("b", "b"), (" c", " c")])]);
    assert_eq!(pieces("## T *x* ##\n"), [is(&[("T ", "T "), ("x", "x")])]);
    assert_eq!(pieces("One\ntwo\n===\n"), [is(&[("One", "One"), (" ", "\n"), ("two", "two")])]);
    assert_eq!(pieces("- **x** y\n- [ ] t\n"), [is(&[("x", "x"), (" y", " y")]), is(&[("t", "t")])]);
    // A line break is one step, with what the next line starts with.
    assert_eq!(pieces("> a\n> b\n"), [is(&[("a", "a"), (" ", "\n> "), ("b", "b")])]);
    assert_eq!(pieces("- a  \r\n  b\\\r\n  c\r\n"), [is(&[
        ("a", "a"), ("\n", "  \r\n  "), ("b", "b"), ("\n", "\\\r\n  "), ("c", "c"),
    ])]);
    assert_eq!(pieces("> `a\n> b` c\n"), [is(&[("a", "a"), (" ", "\n> "), ("b", "b"), (" c", " c")])]);
    // Blocks start where their marks do.
    let blocks = parse("- **x** y\n").blocks;
    assert_eq!(blocks[0].src.start, 2);
    assert_eq!(parse("- \\*x\n").blocks[0].src.start, 2);
}

#[test]
fn html_has_no_places() {
    assert_eq!(pieces("<p>some <b>text</b></p>\n"), [is(&[])]);
}

#[test]
fn places_hold_for_any_document() {
    let parts = [
        "a", "bc ", " ", "\n", "\n\n", "  \n", "\\\n", "\r\n", "> ", "- ", "1. ", "# ", "\n===\n", "**", "*", "`", "&amp;",
        "\\", "[x](y)", "<b>", "</b>", "<br>", "~", "==", "--", "|", "    ", "- [ ] ", "é", "<p>", "```\n", "![i](j)",
    ];
    let mut seed = 5u32;
    for _ in 0..30_000 {
        let mut source = String::new();
        for _ in 0..12 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            source += parts[(seed >> 16) as usize % parts.len()];
        }
        for block in parse_with(&source, ALL).blocks {
            let (Kind::Paragraph(rich) | Kind::Heading { text: rich, .. }) = &block.kind else { continue };
            if rich.pieces.is_empty() {
                continue;
            }
            let (mut text, mut src) = (0, 0);
            for piece in &rich.pieces {
                assert_eq!(piece.text.start, text, "{source:?} {block:?}");
                assert!(piece.src.start >= src && !piece.text.is_empty() && !piece.src.is_empty(), "{source:?} {block:?}");
                let written = source.get(block.src.start + piece.src.start..block.src.start + piece.src.end);
                assert!(written.is_some(), "{source:?} {block:?}");
                if piece.exact {
                    assert_eq!(written, Some(&rich.text[piece.text.clone()]), "{source:?} {block:?}");
                }
                (text, src) = (piece.text.end, piece.src.end);
            }
            assert_eq!(text, rich.text.len(), "{source:?} {block:?}");
        }
    }
}

/// Parses with the caret at `¦`: the texts, and where the block with the caret is.
fn open(marked: &str) -> (Vec<String>, Option<usize>) {
    let caret = marked.find('¦').unwrap();
    let source = marked.replace('¦', "");
    let place = open_place(&source, caret);
    let doc = parse_open(&source, Syntax::default(), place);
    let shown = |block: &Block| match &block.kind {
        Kind::Paragraph(rich) => rich.text.clone(),
        Kind::Heading { level, text, .. } => format!("h{level} {}", text.text),
        other => format!("{other:?}").chars().take_while(|c| c.is_alphabetic()).collect(),
    };
    let at = place.and_then(|place| doc.blocks.iter().find(|block| block.src.start <= place && place <= block.src.end));
    (doc.blocks.iter().map(shown).collect(), at.map(|block| block.src.start))
}

fn texts(marked: &str) -> Vec<String> {
    open(marked).0
}

#[test]
fn an_empty_line_with_the_caret_is_a_paragraph() {
    assert_eq!(open("¦"), (vec!["".into()], Some(0)));
    assert_eq!(open("a\n\n¦\n\nb\n"), (vec!["a".into(), "".into(), "b".into()], Some(3)));
    assert_eq!(texts("> a\n>\n> ¦\n"), ["a", ""]);
    assert_eq!(texts("- a\n- ¦\n- b\n"), ["a", "", "b"]);
    assert_eq!(texts("- [ ] ¦\n"), [""]);
    assert_eq!(texts("## ¦\n"), ["h2 "]);
    assert_eq!(texts("a  \n¦\n"), ["a\n"]);
    assert_eq!(texts("[^1]: ¦"), [""]);
    // Elsewhere nothing is added.
    assert_eq!(texts("a¦\n\nb\n"), ["a", "b"]);
    assert_eq!(texts("```\n¦\n```\n"), ["Code"]);
    assert_eq!(texts("|a|\n|-|\n|¦|\n"), ["Table"]);
}

#[test]
fn half_typed_marks_are_letters_until_the_caret_leaves() {
    for mark in ["#", "###", "-", "+", "*", "1.", "12)", ">", "---", "***", "--"] {
        assert_eq!(texts(&format!("a\n\n{mark}¦\n\nb\n")), ["a", mark, "b"]);
    }
    assert_eq!(texts("- -¦\n"), ["-"]);
    assert_eq!(texts("- [ ]¦\n"), ["[ ]"]);
    assert_eq!(texts("a\n\n#b¦\n"), ["a", "#b"]);
    assert_eq!(texts("a\n\n# ¦\n"), ["a", "h1 "]);
}

#[test]
fn places_after_the_line_with_the_caret_are_right() {
    let source = "a\n\n\n\nb **c** `d`\n\n|x|\n|-|\n";
    let plain = parse(source).blocks;
    let blocks = parse_open(source, Syntax::default(), Some(3)).blocks;
    assert_eq!((blocks.len(), &blocks[2..]), (4, &plain[1..]));
    // Also in the same block.
    let blocks = parse_open("- \n", Syntax::default(), Some(2)).blocks;
    assert_eq!((blocks[0].src.start, rich(&blocks[0]).pieces.len()), (2, 0));
}

/// Each line of the code in the source, after the spaces that aren't there. `None` if it can't be
/// edited.
fn code(source: &str) -> Option<Vec<(usize, String)>> {
    let mut out = Vec::new();
    for block in parse(source).blocks {
        let Kind::Code { text, lines, .. } = block.kind else { continue };
        let lines = lines?;
        assert!(lines.is_empty() && text.is_empty() || lines.len() == text.split('\n').count(), "{source:?}");
        for (line, text) in lines.iter().zip(text.split('\n')) {
            let at = block.src.start + line.at;
            assert_eq!(&source[at..at + text.len() - line.extra], &text[line.extra..], "{source:?}");
            assert!(text[..line.extra].bytes().all(|b| b == b' '), "{source:?}");
            out.push((at, text.to_string()));
        }
    }
    Some(out)
}

fn lines(parts: &[(usize, &str)]) -> Option<Vec<(usize, String)>> {
    Some(parts.iter().map(|(at, text)| (*at, text.to_string())).collect())
}

#[test]
fn lines_of_code_have_a_place() {
    assert_eq!(code("```rust\nfn a() {\n\n\tx();\n}\n```\n"), lines(&[(8, "fn a() {"), (17, ""), (18, "\tx();"), (24, "}")]));
    assert_eq!(code("```\r\na\r\n\r\nb\r\n```\r\n"), lines(&[(5, "a"), (8, ""), (10, "b")]));
    // The parser doesn't see the end of a block that has only these at the end of its lines.
    assert_eq!(code("```\ra\rb\r```\r\rtext\r"), None);
    assert_eq!(code("- b\n  ```\n  c\n    d\n\n  e\n  ```\n"), lines(&[(12, "c"), (16, "  d"), (20, ""), (23, "e")]));
    assert_eq!(code("> ~~~py\n> d\n>\n>e\n> ~~~\n"), lines(&[(10, "d"), (13, ""), (15, "e")]));
    assert_eq!(code("  ```\n  a\n b\n  ```\n"), lines(&[(8, "a"), (11, "b")]));
    // An empty line at the end, and only that.
    assert_eq!(code("```\na\n\n```\n"), lines(&[(4, "a"), (6, "")]));
    assert_eq!(code("```\n\n```\n"), lines(&[(4, "")]));
    // Nothing there yet.
    assert_eq!(code("```\n```\n"), lines(&[]));
    assert_eq!(code("```"), lines(&[]));
    // Not closed.
    assert_eq!(code("```\nno end"), lines(&[(4, "no end")]));
    assert_eq!(code("```\na\n"), lines(&[(4, "a")]));
}

#[test]
fn part_of_a_tab_is_not_in_the_source() {
    assert_eq!(code("- ```\n\tz\n  ```\n"), lines(&[(7, "  z")]));
}

#[test]
fn some_code_has_no_places() {
    assert_eq!(code("    four\n"), None);
    assert_eq!(code("    ```\n"), None);
    assert_eq!(code("---\ntitle: x\n---\n"), None);
}

#[test]
fn parts_of_long_code_start_at_their_first_line() {
    let body: Vec<String> = (0..CODE_CHUNK_LINES * 2 + 5).map(|i| format!("line {i}")).collect();
    let source = format!("a\n\n> ```\n> {}\n> ```\n\nb\n", body.join("\n> "));
    let found = code(&source).unwrap();
    assert_eq!(found.iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>(), body);
    let blocks = parse(&source).blocks;
    assert_eq!(blocks.len(), 5);
    assert!(source[blocks[1].src.start..].starts_with("```\n"));
    assert!(source[blocks[2].src.start..].starts_with("line 100\n"));
    assert!(source[blocks[3].src.start..].starts_with("line 200\n"));
    assert_eq!((blocks[1].src.end, blocks[2].src.end), (blocks[2].src.start, blocks[3].src.start));
    assert!(source[..blocks[3].src.end].ends_with("```"));
}

#[test]
fn places_of_code_hold_for_any_document() {
    let parts = [
        "a", " ", "\n", "\n", "\n\n", "\r\n", "\r", "\t", "> ", ">", "- ", "1. ", "```", "```\n", "~~~", "~~~\n", "````\n",
        "  ", "    ", "é", "&amp;", "\\", "`", "[^1]: ", "\0", "---\n",
    ];
    let mut seed = 5u32;
    let mut editable = 0;
    for _ in 0..60_000 {
        let mut source = String::new();
        for _ in 0..12 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            source += parts[(seed >> 16) as usize % parts.len()];
        }
        editable += code(&source).is_some_and(|lines| !lines.is_empty()) as usize;
    }
    assert!(editable > 5000, "{editable}");
}

#[test]
fn the_caret_does_not_split_code() {
    for source in [
        "- ```\n  a\n¦\n  b\n  ```\n\nc\n",
        "- ```\n¦\n",
        "- ```\n  a\n¦\n",
        "> - ```\n>   a\n>¦\n>   ```\n",
        "[^1]: ```\n    a\n¦\n    ```\n",
    ] {
        let at = source.find('¦').unwrap();
        let source = source.replace('¦', "");
        let blocks = parse_open(&source, Syntax::default(), open_place(&source, at)).blocks;
        assert_eq!(blocks, parse(&source).blocks, "{source:?}");
    }
    // Below the code it is a new paragraph.
    let source = "- ```\n  a\n  ```\n\n\n\n";
    assert_eq!(parse_open(source, Syntax::default(), open_place(source, 17)).blocks.len(), 2);
}
