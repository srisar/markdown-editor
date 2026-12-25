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
