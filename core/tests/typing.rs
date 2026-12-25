//! Typing in paragraphs, headings, items and quotes. `¦` is the caret, `«` and `»` a selection.
use mdcore::cells::{self, Place};
use mdcore::edit::Change;
use mdcore::model::*;
use mdcore::typing::Target;

/// The source without marks, and the selection.
fn read(marked: &str) -> (String, std::ops::Range<usize>) {
    if let Some(at) = marked.find('¦') {
        return (marked.replace('¦', ""), at..at);
    }
    let start = marked.find('«').unwrap();
    let end = marked.find('»').unwrap() - '«'.len_utf8();
    (marked.replace(['«', '»'], ""), start..end)
}

fn act(marked: &str, what: impl Fn(&Target, std::ops::Range<usize>) -> Change) -> String {
    let (source, selection) = read(marked);
    let doc = parse_open(&source, Syntax::default(), open_place(&source, selection.end));
    let find = |byte| cells::find(&source, &doc.blocks, byte, Syntax::default());
    let at = find(selection.end).unwrap_or_else(|| panic!("no place in {marked:?}"));
    let target = Target::new(&source, &doc.blocks[at.block], at.row, at.column, Syntax::default()).unwrap();
    let change = what(&target, selection);
    let mut out = source.clone();
    out.replace_range(change.range, &change.text);
    out.insert(change.select.end, '¦');
    out
}

fn insert(marked: &str, new: &str) -> String {
    act(marked, |target, selection| target.insert(selection, new))
}

/// Types one letter after the other.
fn type_in(marked: &str, text: &str) -> String {
    text.chars().fold(marked.to_string(), |marked, c| insert(&marked, &c.to_string()))
}

fn delete(marked: &str) -> String {
    act(marked, |target, selection| target.delete(target.to_text(selection.start)..target.to_text(selection.end)))
}

#[test]
fn places_go_both_ways() {
    let source = "# T *x* #\n\n> a **b**\n> c\n\n- d\n- \n";
    let doc = parse(source);
    let find = |byte| cells::find(source, &doc.blocks, byte, Syntax::default());
    let at = |block, offset| Some(Place { block, row: 0, column: 0, offset });
    assert_eq!(find(2), at(0, 0));
    assert_eq!(find(5), at(0, 2));
    assert_eq!(find(source.find("b**").unwrap() + 1), at(1, 3));
    assert_eq!(find(source.find("c\n").unwrap() + 1), at(1, 5));
    assert_eq!(find(source.find("d\n").unwrap()), at(2, 0));
    assert_eq!(find(source.len() - 1), at(3, 0));
    // Marks at the start of a line belong to the text after them.
    assert_eq!((find(0), find(source.find("- d").unwrap())), (at(0, 0), at(2, 0)));
    for (index, block) in doc.blocks.iter().enumerate() {
        let target = Target::new(source, block, 0, 0, Syntax::default()).unwrap();
        let (Kind::Paragraph(rich) | Kind::Heading { text: rich, .. }) = &block.kind else { panic!() };
        for offset in 0..=rich.text.len() {
            assert_eq!(target.to_text(target.to_source(offset, true)), offset, "{index} {offset}");
        }
    }
    assert!(Target::new("<p>x</p>\n", &parse("<p>x</p>\n").blocks[0], 0, 0, Syntax::default()).is_none());
}

#[test]
fn letters_go_where_the_caret_is() {
    assert_eq!(insert("ab¦\n", "c"), "abc¦\n");
    assert_eq!(insert("# T¦ #\n", "x"), "# Tx¦ #\n");
    assert_eq!(insert("> a\n> b¦\n", "x"), "> a\n> bx¦\n");
    assert_eq!(insert("- a\n- ¦\n", "x"), "- a\n- x¦\n");
    assert_eq!(insert("a **b¦**\n", " "), "a **b** ¦\n");
    assert_eq!(insert("a **«b»** c\n", "x"), "a **x¦** c\n");
    assert_eq!(insert("a\n\n¦\n\nb\n", "x"), "a\n\nx¦\n\nb\n");
    assert_eq!(insert("a ¦\n", "|"), "a |¦\n");
}

#[test]
fn deleting_leaves_no_marks_behind() {
    assert_eq!(delete("a **«b»** c\n"), "a ¦ c\n");
    assert_eq!(delete("«a»\n"), "¦\n");
    assert_eq!(delete("> a«\n> »b\n"), "> a¦b\n");
    assert_eq!(delete("# «T» #\n"), "# ¦ #\n");
    assert_eq!(delete("a «b\nc» d\n"), "a ¦ d\n");
    assert_eq!(delete("[l](u)«  »\n"), "[l](u)¦\n");
    // An empty item right below text would make that a heading.
    assert_eq!(delete("text\n- «a»\n"), "text\n\n- ¦\n");
    assert_eq!(delete("> text\r\n> - «a»\r\n"), "> text\r\n>\r\n> - ¦\r\n");
    assert_eq!(delete("- a\n  b\n- «c»\n"), "- a\n  b\n- ¦\n");
}

#[test]
fn a_line_that_becomes_empty_does_not_split_the_paragraph() {
    assert_eq!(delete("a\n«b»\nc\n"), "a ¦ c\n");
    assert_eq!(delete("> a\n> «b»\n> c\n"), "> a ¦ c\n");
    assert_eq!(delete("«a»\nb\n"), "¦ b\n");
    assert_eq!(delete("a\n«b»\n"), "a ¦\n");
    assert_eq!(delete("a  \n«b»  \nc\n"), "a  \n¦<br>c\n");
    assert_eq!(delete("a  \n«b»\nc\n"), "a  \n¦c\n");
}

#[test]
fn text_never_turns_into_something_else() {
    assert_eq!(delete("«a»- b\n"), "¦\\- b\n");
    assert_eq!(delete("«a»1. b\n"), "¦1\\. b\n");
    assert_eq!(delete("«a»# b\n"), "¦\\# b\n");
    assert_eq!(delete("«a»> b\n"), "¦\\> b\n");
    assert_eq!(delete("x\n«a»- b\n"), "x\n¦\\- b\n");
    assert_eq!(delete("x\n«a»===\n"), "x\n¦\\===\n");
    assert_eq!(delete("- «a»- b\n"), "- ¦\\- b\n");
    assert_eq!(delete("«abc»    d\n"), "¦ d\n");
    assert_eq!(type_in("¦\n\nb\n", "```x"), "\\```x¦\n\nb\n");
    assert_eq!(insert("¦\n", "<div>"), "\\<div>¦\n");
    assert_eq!(insert("¦\n", "[a]: b"), "\\[a]: b¦\n");
    assert_eq!(insert("# C ¦\n", "#"), "# C \\#¦\n");
    assert_eq!(insert("¦\n", "a | b\n--- | ---"), "a | b\n\\--- | ---¦\n");
}

#[test]
fn tags_that_show_nothing_stay_text() {
    assert_eq!(type_in("a List¦", "<String> x"), "a List\\<String> x¦");
    assert_eq!(type_in("|a¦|\n|-|\n", "<T> x"), "|a\\<T> x¦|\n|-|\n");
    assert_eq!(type_in("¦", "<T> x"), "\\<T> x¦");
    assert_eq!(type_in("a ¦", "<!-- b -->"), "a \\<!-- b -->¦");
    assert_eq!(type_in("a ¦", "<b>x</b>"), "a <b>x</b>¦");
    assert_eq!(type_in("a ¦", "<https://x.y>"), "a <https://x.y>¦");
    assert_eq!(type_in("a 2 < 3 and 4 ¦", "> 3"), "a 2 < 3 and 4 > 3¦");
}

#[test]
fn marks_take_effect_at_the_space() {
    for (mark, kind) in [("#", "h1"), ("###", "h3"), ("-", "Item"), ("1.", "Number(1)"), (">", "Quote"), ("*", "Item")] {
        let typed = type_in("a\n\n¦\n\nb\n", mark);
        assert_eq!(typed, format!("a\n\n{mark}¦\n\nb\n"));
        let typed = type_in(&typed, " x");
        assert_eq!(typed, format!("a\n\n{mark} x¦\n\nb\n"));
        let doc = parse(&typed.replace('¦', ""));
        let shown = match &doc.blocks[1].kind {
            Kind::Heading { level, .. } => format!("h{level}"),
            _ => format!("{:?}", doc.blocks[1].containers),
        };
        assert!(shown.contains(kind), "{shown}");
        // Without the space, or later in the text, they are letters.
        assert_eq!(parse(&type_in("¦\n", &format!("{mark}x")).replace('¦', "")).blocks[0].containers, []);
    }
    assert_eq!(type_in("- ¦\n", "[ ] x"), "- [ ] x¦\n");
    assert_eq!(type_in("-¦foo\n", " "), "- ¦foo\n");
    assert_eq!(type_in("a  \n¦\n", "- x"), "a  \n\\- x¦\n");
}

#[test]
fn text_splits_with_its_look() {
    let halves = |marked: &str| {
        let (source, at) = read(marked);
        let doc = parse(&source);
        let target = Target::new(&source, &doc.blocks[0], 0, 0, Syntax::default()).unwrap();
        target.halves(target.to_text(at.start), target.to_text(at.end))
    };
    let is = |left: &str, right: &str| (left.to_string(), right.to_string());
    assert_eq!(halves("ab¦cd\n"), is("ab", "cd"));
    assert_eq!(halves("**bo¦ld** x\n"), is("**bo**", "**ld** x"));
    assert_eq!(halves("**bold¦** x\n"), is("**bold**", " x"));
    assert_eq!(halves("a [li¦nk](u) b\n"), is("a [li](u)", "[nk](u) b"));
    assert_eq!(halves("a¦  \nb\n"), is("a", "b"));
    assert_eq!(halves("a «b\n**c»d**\n"), is("a ", "**d**"));
    assert_eq!(halves("# ¦T\n"), is("", "T"));
    assert_eq!(halves("a\\\nb¦\n"), is("a\\\nb", ""));
    assert_eq!(halves("a\\\n¦b\n"), is("a", "b"));
}

#[test]
fn any_edit_shows_what_was_meant() {
    let parts = [
        "a", "bc ", " ", "\n", "  \n", "- ", "1. ", "# ", "===", "**", "*", "`", "\\", "[x](y)", "<b>", "</b>", "~~", "|",
        "    ", "---", "é", "```", "&amp;", "> ", "+", "#",
    ];
    let mut seed = 9u32;
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % below
    };
    let shown = |block: &Block| match &block.kind {
        Kind::Paragraph(rich) | Kind::Heading { text: rich, .. } => rich.text.clone(),
        other => format!("{other:?}"),
    };
    let mut tried = 0;
    for _ in 0..12_000 {
        let content: String = (0..7).map(|_| parts[next(parts.len())]).collect();
        let source = format!("before\n\n{content}\n\nafter\n");
        let doc = parse(&source);
        if doc.blocks.len() != 3 || !matches!(doc.blocks[1].kind, Kind::Paragraph(_) | Kind::Heading { .. }) {
            continue;
        }
        let Some(target) = Target::new(&source, &doc.blocks[1], 0, 0, Syntax::default()) else { continue };
        let text = shown(&doc.blocks[1]);
        if shown(&doc.blocks[2]) != "after" {
            continue;
        }
        let boundary = |at: usize| (0..=at).rev().find(|at| text.is_char_boundary(*at)).unwrap();
        let (a, b) = (boundary(next(text.len() + 1)), boundary(next(text.len() + 1)));
        let (a, b) = (a.min(b), a.max(b));
        if a == b {
            continue;
        }
        tried += 1;
        let change = target.delete(a..b);
        let mut out = source.clone();
        out.replace_range(change.range.clone(), &change.text);
        let after = parse_open(&out, Syntax::default(), open_place(&out, change.select.end));
        let first = after.blocks.first().map(shown);
        let last = after.blocks.last().map(shown);
        assert_eq!((first.as_deref(), last.as_deref()), (Some("before"), Some("after")), "{source:?} {a}..{b} {out:?}");
        assert!(after.blocks.len() == 3, "{source:?} {a}..{b} {out:?} {:#?}", after.blocks);
        assert_eq!(after.blocks[1].containers, doc.blocks[1].containers, "{source:?} {a}..{b} {out:?}");
    }
    assert!(tried > 2000, "{tried}");
}

const SMART: Syntax = Syntax { links: true, subscript: false, superscript: false, highlight: false, alerts: true, smart: true };

fn target_of(source: &str, syntax: Syntax, what: impl Fn(&Target) -> Change) -> String {
    let doc = parse_with(source, syntax);
    let change = what(&Target::new(source, &doc.blocks[0], 0, 0, syntax).unwrap());
    let mut out = source.to_string();
    out.replace_range(change.range, &change.text);
    out
}

#[test]
fn blanks_at_the_end_do_no_harm() {
    assert_eq!(delete("# Tit«le\t»\n"), "# Tit¦\n");
    assert_eq!(delete("We have\n10«. »"), "We have\n10¦");
    assert_eq!(delete("# Title«\t»\n"), "# Title¦\n");
}

#[test]
fn an_underlined_heading_can_be_a_mark() {
    assert_eq!(insert("«Title»\n===\n", "#"), "\\#¦\n===\n");
    assert_eq!(delete("«\\#»\n===\n"), "¦\n");
    assert_eq!(delete("«Title»\n---\n\nb\n"), "¦\n\nb\n");
    assert_eq!(delete("> «Title»\r\n> ---\r\n"), "> ¦\r\n");
}

#[test]
fn hidden_marks_are_not_typed_marks() {
    assert_eq!(insert("*¦Note* this.\n", " "), "*¦Note* this.\n");
    assert_eq!(insert("*¦\n", " "), "* ¦\n");
}

#[test]
fn a_mark_before_a_link_is_text() {
    assert_eq!(insert("See ¦[docs](u)\n", "!"), "See \\!¦[docs](u)\n");
    assert_eq!(insert("See¦ it\n", "!"), "See!¦ it\n");
    assert_eq!(insert("|¦[docs](u)|\n|-|\n", "!"), "|\\!¦[docs](u)|\n|-|\n");
}

#[test]
fn a_backslash_stays() {
    assert_eq!(type_in("¦", "\\\\srv\\docs"), "\\\\\\srv\\docs¦");
    assert_eq!(type_in("C:¦", "\\.git"), "C:\\\\.git¦");
    assert_eq!(insert("a¦.b\n", "\\"), "a\\\\¦.b\n");
    assert_eq!(insert("a¦\nb\n", "\\"), "a\\\\¦\nb\n");
    assert_eq!(type_in("a ¦", "\\d"), "a \\d¦");
}

#[test]
fn code_has_the_letters_and_not_the_marks() {
    let code = |marked: &str| act(marked, |target, selection| target.toggle_mark(selection, "`"));
    assert_eq!(code("«see [l](u) y»\n").replace('¦', ""), "`see l y`\n");
    assert_eq!(code("a «5 \\* 3» b\n").replace('¦', ""), "a `5 * 3` b\n");
    assert_eq!(code("a «b» c\n").replace('¦', ""), "a `b` c\n");
}

#[test]
fn what_is_left_of_an_address_is_text() {
    let left = delete("«see <https://e.c»om> x\n").replace('¦', "");
    assert_eq!(copy_text(&parse(&left).blocks, Pos::default(), Pos { offset: 99, ..Pos::default() }), "om x");
}

#[test]
fn a_line_break_does_not_become_letters() {
    assert_eq!(delete("«the»<br>\nend\n"), "¦end\n");
    assert_eq!(delete("«the»<br>\n"), "¦\n");
}

#[test]
fn typographic_letters_are_not_written() {
    let said = "He said \"hello all\" in [the docs](http://x.y) and **bold** -- so.";
    let doc = parse_with(said, SMART);
    let target = Target::new(said, &doc.blocks[0], 0, 0, SMART).unwrap();
    let Kind::Paragraph(rich) = &doc.blocks[0].kind else { panic!() };
    let at = rich.text.find(" all").unwrap();
    assert_eq!(target.halves(at, at), ("He said \"hello".into(), " all\" in [the docs](http://x.y) and **bold** -- so.".into()));
    let deleted = target_of(said, SMART, |target| target.delete(at..at + 4));
    assert_eq!(deleted, said.replace(" all", ""));
}

#[test]
fn an_address_stays_readable() {
    assert_eq!(insert("<https://e.¦com>\n", "<"), "https://e.<¦com\n");
    assert_eq!(insert("<ht¦tps://e.com>\n", ">"), "ht>¦tps://e.com\n");
    assert_eq!(insert("- ¦<br>\n", "\\"), "- \\\\¦<br>\n");
}

#[test]
fn a_sign_over_a_selection_is_text() {
    assert_eq!(insert("[l«ink](u)é»\n", "\\"), "[l\\\\¦](u)\n");
    assert_eq!(insert("«a »[l](u)\n", "!"), "\\!¦[l](u)\n");
    assert_eq!(delete("é<https://e«.»com>\n").replace('¦', ""), "é<https://ecom>\n");
}

#[test]
fn loose_marks_stay_letters() {
    assert_eq!(delete("5 *« »3*it*\n"), "5 \\*¦3*it*\n");
    assert_eq!(delete("C:\\«dir»*it*\n"), "C:\\\\¦*it*\n");
    assert_eq!(delete("C:\\«dir» it\n"), "C:\\¦ it\n");
}

#[test]
fn spaces_do_not_make_code() {
    assert_eq!(delete("   «one» two\n"), "   ¦two\n");
    assert_eq!(delete("a\n\n   «one» two\n"), "a\n\n   ¦two\n");
}

#[test]
fn a_colon_does_not_hide_text() {
    assert_eq!(insert("[ref]¦word\n", ":"), "\\[ref]:¦word\n");
    assert_eq!(insert("a [ref]¦word\n", ":"), "a [ref]:¦word\n");
    assert_eq!(insert("<¦https://e.com>\n", "!"), "!¦https://e.com\n");
}
