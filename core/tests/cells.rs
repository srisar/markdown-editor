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

// ---- Editing. `¦` is the caret.

use mdcore::cells::{self, Target};
use mdcore::edit::Change;

fn apply(source: &str, change: &Change) -> String {
    let mut out = source.to_string();
    out.replace_range(change.range.clone(), &change.text);
    out.insert(change.select.end, '¦');
    out
}

/// The markdown of a cell, after doing something to a part of its text.
fn change(content: &str, text: std::ops::Range<usize>, what: impl Fn(&Target, std::ops::Range<usize>) -> Change) -> String {
    let source = format!("| z | {content} |\n|---|---|\n| n | o |\n");
    let blocks = parse_with(&source, ALL).blocks;
    let target = Target::new(&source, &blocks[0], 0, 1, ALL).unwrap();
    let change = what(&target, text);
    let result = apply(&source, &change);
    let after = result.strip_prefix("| z | ").and_then(|rest| rest.strip_suffix(" |\n|---|---|\n| n | o |\n"));
    after.unwrap_or_else(|| panic!("changed something else: {result:?}")).to_string()
}

fn delete(content: &str, text: std::ops::Range<usize>) -> String {
    change(content, text, |target, text| target.delete(text))
}

fn insert(content: &str, text: std::ops::Range<usize>, new: &str) -> String {
    change(content, text, |target, text| {
        let selection = if text.is_empty() {
            let at = target.to_source(text.start, true);
            at..at
        } else {
            target.to_source(text.start, false)..target.to_source(text.end, true)
        };
        target.insert(selection, new)
    })
}

#[test]
fn typing_goes_where_the_caret_is() {
    assert_eq!(insert("abc", 1..1, "x"), "ax¦bc");
    assert_eq!(insert("abc", 0..0, "x"), "x¦abc");
    assert_eq!(insert("abc", 3..3, " "), "abc ¦");
    assert_eq!(insert("abc", 1..2, "é"), "aé¦c");
    // Bold text goes on at its end, but a space there would undo it.
    assert_eq!(insert("**ab** c", 2..2, "x"), "**abx¦** c");
    assert_eq!(insert("**ab** c", 2..2, " "), "**ab** ¦ c");
    assert_eq!(insert("a **b**", 2..2, " "), "a  ¦**b**");
    assert_eq!(insert("==ab==", 2..2, " "), "==ab== ¦");
    assert_eq!(insert("`ab`", 2..2, " "), "`ab ¦`");
    assert_eq!(insert("[ab](u)", 2..2, " "), "[ab ¦](u)");
    // Typed markdown works.
    assert_eq!(insert("**ab", 4..4, "*"), "**ab*¦");
    // Replacing all of something bold leaves no marks behind.
    assert_eq!(insert("a **b** c", 2..3, "x"), "a x¦ c");
}

#[test]
fn text_from_elsewhere_stays_in_its_cell() {
    assert_eq!(cells::clean("a|b\r\nc\nd\te"), r"a\|b c d e");
    assert_eq!(cells::clean("a\n"), "a");
    assert_eq!(cells::clean("\n"), "");
    assert_eq!(cells::clean(r"a\|b"), r"a\|b");
}

#[test]
fn deleting_leaves_no_marks_behind() {
    assert_eq!(delete("abc", 1..2), "a¦c");
    assert_eq!(delete("a **b** c", 2..3), "a ¦ c");
    assert_eq!(delete("**bc**", 0..1), "**¦c**");
    assert_eq!(delete("**bc**", 1..2), "**b¦**");
    assert_eq!(delete("***b***", 0..1), "¦");
    assert_eq!(delete("a ==b==", 2..3), "a ¦");
    assert_eq!(delete("`b` c", 0..1), "¦ c");
    assert_eq!(delete("[b](u) c", 0..1), "¦ c");
    assert_eq!(delete("<b>b</b> c", 0..1), "¦ c");
    // Part of it, and across its edges.
    assert_eq!(delete("**abc** d", 1..5), "**a¦**");
    assert_eq!(delete("a **bcd**", 0..3), "¦**cd**");
    assert_eq!(delete("**a** and *b*", 1..7), "**a**¦");
}

#[test]
fn single_steps_are_deleted_whole() {
    assert_eq!(delete("a &amp; b", 2..3), "a ¦ b");
    assert_eq!(delete(r"a\|b", 1..2), "a¦b");
    assert_eq!(delete("a<br>b", 1..2), "a¦b");
    assert_eq!(delete("a ![p](q) b", 2..5), "a ¦ b");
}

#[test]
fn places_go_both_ways() {
    let source = "x\n\n| a **b** &amp; |  |\n|---|---|\n||\n";
    let blocks = parse_with(source, ALL).blocks;
    let cell = |row, column| Target::new(source, &blocks[1], row, column, ALL).unwrap();
    let first = cell(0, 0);
    let at = |text: &str| source.find(text).unwrap();
    assert_eq!(first.to_source(3, true), at("** &amp;"));
    assert_eq!(first.to_source(3, false), at(" &amp;"));
    assert_eq!(first.to_source(2, false), at("b**"));
    assert_eq!(first.to_source(5, true), at("&amp;") + 5);
    // Beyond the text are the spaces that markdown doesn't show.
    assert_eq!(first.to_source(6, true), at("&amp;") + 6);
    for offset in 0..=6 {
        assert_eq!(first.to_text(first.to_source(offset, true)), offset);
    }
    // In the middle of a mark or an entity.
    assert_eq!((first.to_text(at("**") + 1), first.to_text(at("&amp;") + 2)), (2, 5));
    let empty = cell(0, 1);
    assert_eq!((empty.to_source(0, true), empty.to_text(at("|  |") + 2)), (at("|  |") + 2, 0));

    let found = |byte| cells::find(source, &blocks, byte, ALL).map(|place| (place.block, place.row, place.column, place.offset));
    assert_eq!(found(at("b**")), Some((1, 0, 0, 2)));
    assert_eq!(found(at("|  |") + 2), Some((1, 0, 1, 0)));
    assert_eq!(found(at("||") + 1), Some((1, 1, 0, 0)));
    assert_eq!((found(0), found(at("|---") + 2)), (None, None));
}

#[test]
fn any_edit_stays_in_its_cell() {
    let parts = ["**", "*", "`", "é", "x y", " ", "\\|", "&amp;", "<br>", "==", "~", "[", "](c)", "😀", "a", "b"];
    let mut seed = 5u32;
    let mut random = |below: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % below
    };
    for _ in 0..4_000 {
        let content: String = (0..7).map(|_| parts[random(parts.len())]).collect();
        let source = format!("| {content} | z |\n|---|---|\n");
        let blocks = parse_with(&source, ALL).blocks;
        let Kind::Table { rows, .. } = &blocks[0].kind else { continue };
        if rows[0].len() != 2 || rows[0][1].rich.text != "z" {
            continue;
        }
        let target = Target::new(&source, &blocks[0], 0, 0, ALL).unwrap();
        let text = &rows[0][0].rich.text;
        let mut ends: Vec<usize> = text.char_indices().map(|(at, _)| at).chain([text.len()]).collect();
        let (a, b) = (ends.swap_remove(random(ends.len())), 0);
        let b = if ends.is_empty() { b } else { ends[random(ends.len())] };
        let range = a.min(b)..a.max(b);
        let at = target.to_source(range.start, true);
        let place = random(3);
        for change in [target.delete(range.clone()), target.insert(at..at, ["q", " ", "\\|"][place])] {
            let mut result = source.clone();
            result.replace_range(change.range.clone(), &change.text);
            assert!(result.starts_with("| ") && result.ends_with(" | z |\n|---|---|\n"), "{source:?} {change:?}");
            assert!(result.is_char_boundary(change.select.end), "{source:?} {change:?}");
        }
    }
}
