use mdcore::model::*;

const ALL: Syntax =
    Syntax { links: true, subscript: true, superscript: true, highlight: true, alerts: true, smart: true };

/// The first table, and where it starts.
fn table(source: &str, syntax: Syntax) -> (usize, Vec<Vec<Cell>>) {
    let blocks = parse_with(source, syntax).blocks;
    let found = blocks.into_iter().find_map(|block| match block.kind {
        Kind::Table { rows, .. } => Some((block.src.start, rows)),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no table in {source:?}"))
}

/// Text and source of each piece of a cell with this markdown in it.
fn pieces(content: &str) -> Vec<(String, String)> {
    let source = format!("before\n\n| {content} | z |\n|---|---|\n");
    let (start, rows) = table(&source, ALL);
    let cell = &rows[0][0];
    assert_eq!(&source[start + cell.src.start..start + cell.src.end], format!(" {content} "));
    let part = |piece: &Piece| {
        let src = &source[start + piece.src.start..start + piece.src.end];
        (cell.rich.text[piece.text.clone()].to_string(), src.to_string())
    };
    cell.pieces.iter().map(part).collect()
}

fn is(parts: &[(&str, &str)]) -> Vec<(String, String)> {
    parts.iter().map(|(text, src)| (text.to_string(), src.to_string())).collect()
}

#[test]
fn cells_know_where_their_text_came_from() {
    assert_eq!(pieces("abc"), is(&[("abc", "abc")]));
    assert_eq!(pieces("a **b** c"), is(&[("a ", "a "), ("b", "b"), (" c", " c")]));
    assert_eq!(pieces("[text](u)"), is(&[("text", "text")]));
    assert_eq!(pieces("a ==b== c^2^"), is(&[("a ", "a "), ("b", "b"), (" c", " c"), ("2", "2")]));
    assert_eq!(pieces("`co``de`"), is(&[("co``de", "co``de")]));
    assert_eq!(pieces("`` a`b ``"), is(&[("a`b", "a`b")]));
    assert_eq!(pieces("$x$"), is(&[("x", "x")]));
}

#[test]
fn what_differs_from_its_source_is_one_step() {
    assert_eq!(pieces("x &amp; y"), is(&[("x ", "x "), ("&", "&amp;"), (" y", " y")]));
    assert_eq!(pieces(r"x \| y"), is(&[("x ", "x "), ("|", r"\|"), (" y", " y")]));
    assert_eq!(pieces(r"\*a"), is(&[("*", r"\*"), ("a", "a")]));
    assert_eq!(pieces(r"a\\b"), is(&[("a", "a"), ("\\", r"\\"), ("b", "b")]));
    assert_eq!(pieces(r"`c\|d`"), is(&[("c", "c"), ("|", r"\|"), ("d", "d")]));
    assert_eq!(pieces("a<br>b"), is(&[("a", "a"), ("\n", "<br>"), ("b", "b")]));
    assert_eq!(pieces("a ![p](q) b"), is(&[("a ", "a "), ("\u{FFFC}", "![p](q)"), (" b", " b")]));
    assert_eq!(pieces("it's -- x"), is(&[("it", "it"), ("’", "'"), ("s ", "s "), ("–", "--"), (" x", " x")]));
}

#[test]
fn empty_and_missing_cells_have_a_place() {
    let source = "| a |  |\n|---|--|\n| b |\n||x|\n";
    let (start, rows) = table(source, ALL);
    assert_eq!((start, &source[rows[0][1].src.clone()], rows[0][1].missing), (0, "  ", false));
    assert_eq!((rows[1][1].src.clone(), rows[1][1].missing), (23..23, true));
    assert_eq!((rows[2][0].src.clone(), rows[2][0].missing), (25..25, false));
    // The last row may have no line break, and no pipe at its end.
    let source = "a|b\n-|-\n1";
    let (_, rows) = table(source, ALL);
    assert_eq!((rows[1][0].src.clone(), rows[1][1].src.clone(), rows[1][1].missing), (8..9, 9..9, true));
}

#[test]
fn tables_in_quotes_and_lists_know_their_place() {
    let source = "> - | a |\n>   |---|\n>   | b |\n";
    let (start, rows) = table(source, ALL);
    let at = |cell: &Cell| source[start + cell.pieces[0].src.start..].chars().next();
    assert_eq!((at(&rows[0][0]), at(&rows[1][0])), (Some('a'), Some('b')));
}

#[test]
fn unchanged_tables_stay_equal_when_text_before_them_grows() {
    let table = "| a | b |\n|---|---|\n| **c** | d |\n";
    let (old, new) = (parse(&format!("x\n\n{table}")), parse(&format!("x y z\n\n{table}")));
    assert_eq!(unchanged(&old.blocks, &new.blocks), (0, 1));
}

#[test]
fn places_hold_for_any_mix_of_marks() {
    let parts = [
        "==", "=", "^", "~", "~~", "*", "**", "`", "é", "x", " ", "\\", "\\|", "![a](b)", "https://x.org/", "\"", "--",
        "<mark>", "</mark>", "[", "](c)", "&amp;", "<br>", "😀", "$", "'",
    ];
    let mut seed = 11u32;
    for _ in 0..20_000 {
        let mut content = String::new();
        for _ in 0..8 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            content += parts[(seed >> 16) as usize % parts.len()];
        }
        let source = format!("| {content} | z |\n|---|---|\n");
        let blocks = parse_with(&source, ALL).blocks;
        let Kind::Table { rows, .. } = &blocks[0].kind else { continue };
        for cell in rows.iter().flatten() {
            let (mut text, mut src) = (0, cell.src.start);
            for piece in &cell.pieces {
                assert_eq!(piece.text.start, text, "{source:?} {cell:?}");
                assert!(piece.src.start >= src && piece.src.end <= cell.src.end, "{source:?} {cell:?}");
                assert!(!piece.text.is_empty() && !piece.src.is_empty(), "{source:?} {cell:?}");
                let (shown, written) = (&cell.rich.text[piece.text.clone()], source.get(piece.src.clone()));
                if piece.exact {
                    assert_eq!(Some(shown), written, "{source:?} {cell:?}");
                }
                (text, src) = (piece.text.end, piece.src.end);
            }
            assert_eq!(text, cell.rich.text.len(), "{source:?} {cell:?}");
        }
    }
}
