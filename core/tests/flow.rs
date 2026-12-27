//! Keys and selections between paragraphs, headings, items and quotes. `¦` is the caret, `«` and
//! `»` a selection.
use mdcore::cells;
use mdcore::edit::Change;
use mdcore::flow::{Page, Point, fill_alert};
use mdcore::model::*;

fn read(marked: &str) -> (String, std::ops::Range<usize>) {
    if let Some(at) = marked.find('¦') {
        return (marked.replace('¦', ""), at..at);
    }
    let start = marked.find('«').unwrap();
    let end = marked.find('»').unwrap() - '«'.len_utf8();
    (marked.replace(['«', '»'], ""), start..end)
}

fn act(marked: &str, what: impl Fn(&Page, Point, Point) -> Option<Change>) -> String {
    let (source, selection) = read(marked);
    let doc = parse_open(&source, Syntax::default(), open_place(&source, selection.end));
    let find = |byte| {
        let found = cells::find(&source, &doc.blocks, byte, Syntax::default());
        found.map(|at| Point { block: at.block, offset: at.offset }).unwrap_or_else(|| panic!("no place in {marked:?}"))
    };
    let eol = if source.contains("\r\n") { "\r\n" } else { "\n" };
    let page = Page { source: &source, blocks: &doc.blocks, syntax: Syntax::default(), eol };
    let Some(change) = what(&page, find(selection.start), find(selection.end)) else {
        return marked.to_string();
    };
    let mut out = source.clone();
    out.replace_range(change.range, &change.text);
    out.insert(change.select.end, '¦');
    out
}

fn enter(marked: &str) -> String {
    act(marked, |page, from, to| page.enter(from, to))
}

fn backspace(marked: &str) -> String {
    act(marked, |page, from, _| page.backspace(from.block))
}

fn delete(marked: &str) -> String {
    act(marked, |page, from, to| if from == to { page.delete_after(from.block) } else { page.replace(from, to, "") })
}

fn indent(marked: &str, inward: bool) -> String {
    act(marked, |page, from, to| page.indent(from, to, inward))
}

fn paste(marked: &str, text: &str) -> String {
    act(marked, |page, from, to| page.paste(from, to, text))
}

#[test]
fn enter_starts_a_paragraph() {
    assert_eq!(enter("a¦\n"), "a\n\n¦\n");
    assert_eq!(enter("a¦"), "a\n\n¦");
    assert_eq!(enter("one ¦two\n\nb\n"), "one\n\n¦two\n\nb\n");
    assert_eq!(enter("one\ntw¦o\n"), "one\ntw\n\n¦o\n");
    assert_eq!(enter("**bo¦ld** x\n"), "**bo**\n\n¦**ld** x\n");
    assert_eq!(enter("a «b» c\n"), "a\n\n¦c\n");
    assert_eq!(enter("a\r\n\r\nb¦c\r\n"), "a\r\n\r\nb\r\n\r\n¦c\r\n");
    assert_eq!(enter("> one ¦two\n> three\n"), "> one\n>\n> ¦two\n> three\n");
    // At the start there is a new paragraph above.
    assert_eq!(enter("a\n\n¦b\n"), "a\n\n¦\n\nb\n");
    assert_eq!(enter("> ¦b\n"), "> ¦\n>\n> b\n");
    // An empty paragraph is enough.
    assert_eq!(enter("a\n\n¦\n"), "a\n\n¦\n");
    // What starts the new paragraph stays text.
    assert_eq!(enter("a¦- b\n"), "a\n\n¦\\- b\n");
    assert_eq!(enter("a\n¦b\n- c\n"), "a\n\n¦b\n- c\n");
}

#[test]
fn enter_after_a_heading_gives_text() {
    assert_eq!(enter("# T¦\n\nx\n"), "# T\n\n¦\n\nx\n");
    assert_eq!(enter("# T¦\nx\n"), "# T\n\n¦\n\nx\n");
    assert_eq!(enter("# One ¦two #\nx\n"), "# One #\n\n¦two\n\nx\n");
    assert_eq!(enter("One\ntw¦o\n===\n"), "One\ntw\n===\n\n¦o\n");
    assert_eq!(enter("# ¦T\n"), "¦\n\n# T\n");
    assert_eq!(enter("a\n\n## ¦\n"), "a\n\n¦\n");
}

#[test]
fn enter_makes_items() {
    assert_eq!(enter("- a¦\n- b\n"), "- a\n- ¦\n- b\n");
    assert_eq!(enter("- a¦b\n"), "- a\n- ¦b\n");
    assert_eq!(enter("- ¦a\n"), "- \n- ¦a\n");
    // Text is not a task because it comes after a mark.
    assert_eq!(enter("- a ¦[ ] b\n"), "- a\n- ¦\\[ ] b\n");
    assert_eq!(enter("text\n- ¦a\n"), "text\n\n- \n- ¦a\n");
    assert_eq!(enter("text\n1.\n1. ¦a\n"), "text\n1.\n\n1. \n2. ¦a\n");
    assert_eq!(enter("1. a¦\n2. b\n"), "1. a\n2. ¦\n2. b\n");
    assert_eq!(enter("- [x] a¦\n"), "- [x] a\n- [ ] ¦\n");
    assert_eq!(enter("* a\n  * b¦\n* c\n"), "* a\n  * b\n  * ¦\n* c\n");
    assert_eq!(enter("- a\n\n- b¦\n"), "- a\n\n- b\n\n- ¦\n");
    assert_eq!(enter("> - a¦\n"), "> - a\n> - ¦\n");
    assert_eq!(enter("- - a¦\n"), "- - a\n  - ¦\n");
    assert_eq!(enter("-\n  - - [ ] a¦\n"), "-\n  - - [ ] a\n    - [ ] ¦\n");
    assert_eq!(enter("- a¦\n  - b\n"), "- a\n- ¦\n  - b\n");
    assert_eq!(enter("9. a¦b\n   - c\n"), "9. a\n10. ¦b\n    - c\n");
    assert_eq!(enter("- a¦\r\n"), "- a\r\n- ¦\r\n");
    assert_eq!(enter("[^1]: a¦\n"), "[^1]: a\n\n    ¦\n");
}

#[test]
fn enter_in_something_empty_leaves_it() {
    assert_eq!(enter("- a\n- ¦\n"), "- a\n\n¦\n");
    assert_eq!(enter("- a\n- ¦\n- b\n"), "- a\n\n¦\n\n- b\n");
    assert_eq!(enter("- a\n  - ¦\n"), "- a\n- ¦\n");
    assert_eq!(enter("1. a\n   - b\n   - ¦\n2. c\n"), "1. a\n   - b\n2. ¦\n2. c\n");
    assert_eq!(enter("- [ ] a\n- [ ] ¦\n"), "- [ ] a\n\n¦\n");
    assert_eq!(enter("> a\n>\n> ¦\n"), "> a\n\n¦\n");
    assert_eq!(enter("> a\n>\n> ¦"), "> a\n\n¦");
    assert_eq!(enter("> [!NOTE]\n> a\n>\n> ¦"), "> [!NOTE]\n> a\n\n¦");
    assert_eq!(enter("> [!NOTE]\r\n> a\r\n>\r\n> ¦"), "> [!NOTE]\r\n> a\r\n\r\n¦");
    assert_eq!(enter("> a\n>\n> ¦\n>\n> b\n"), "> a\n\n¦\n>\n> b\n");
    assert_eq!(enter("> > a\n> >\n> > ¦\n"), "> > a\n>\n> ¦\n");
    assert_eq!(enter("> - a\n> - ¦\n"), "> - a\n>\n> ¦\n");
}

#[test]
fn an_alert_does_not_stay_without_text() {
    assert_eq!(backspace("x\n\n> [!TIP]\n> ¦a\n> b\n\ny\n"), "x\n\n¦a\nb\n\ny\n");
    assert_eq!(backspace("> [!TIP]\n> ¦a\n>\n> b\n"), "¦a\n\n> [!TIP]\n> b\n");
    assert_eq!(enter("> [!NOTE]\n> ¦\n"), "¦\n");
    assert_eq!(backspace("> [!TIP]\n> a\n>\n> ¦b\n"), "> [!TIP]\n> a\n>\n¦b\n");
}

/// Goes into the alert with the title that is block `title`, for typing.
fn fill(source: &str, title: usize) -> Option<String> {
    let blocks = parse(source).blocks;
    assert!(matches!(blocks[title].kind, Kind::AlertTitle(_)), "{source:?}");
    let eol = if source.contains("\r\n") { "\r\n" } else { "\n" };
    if !is_empty_alert(&blocks, title) {
        return None;
    }
    // While the caret is there, the line is shown although the source doesn't have it.
    let end = alert_title(source, blocks[title].src.start).unwrap().0;
    assert_eq!(open_place(source, end), Some(end), "{source:?}");
    let open = parse_open(source, Syntax::default(), Some(end)).blocks;
    assert_eq!(open.len(), blocks.len() + 1, "{source:?}");
    let Kind::Paragraph(rich) = &open[title + 1].kind else { panic!("{source:?}") };
    assert_eq!((rich.text.as_str(), open[title + 1].src.start), ("", end), "{source:?}");
    let without: Vec<Block> = [&open[..=title], &open[title + 2..]].concat();
    assert!(without.iter().map(|block| &block.kind).eq(blocks.iter().map(|block| &block.kind)), "{source:?}");
    let found = cells::find(source, &open, end, Syntax::default()).unwrap();
    assert_eq!((found.block, found.offset), (title + 1, 0), "{source:?}");
    let change = fill_alert(source, end, eol)?;
    let mut out = source.to_string();
    out.replace_range(change.range, &change.text);
    out.insert(change.select.end, '¦');
    Some(out)
}

#[test]
fn an_empty_alert_gets_a_line_to_type_in() {
    let fill = |source, title| fill(source, title).unwrap();
    assert_eq!(fill("> [!TIP]\n\nnormal text", 0), "> [!TIP]\n> ¦\n\nnormal text");
    assert_eq!(fill("> [!TIP]\r\n\r\nnormal text", 0), "> [!TIP]\r\n> ¦\r\n\r\nnormal text");
    assert_eq!(fill("> [!TIP]", 0), "> [!TIP]\n> ¦");
    assert_eq!(fill("a\n\n> [!TIP]\n>\n\nb\n", 1), "a\n\n> [!TIP]\n> ¦\n\nb\n");
    assert_eq!(fill("a\n\n> [!TIP]\n> \n\nb\n", 1), "a\n\n> [!TIP]\n> ¦\n\nb\n");
    assert_eq!(fill("- > [!TIP]\n\nb\n", 0), "- > [!TIP]\n  > ¦\n\nb\n");
    assert_eq!(fill("> > [!TIP]\n\nb\n", 0), "> > [!TIP]\n> > ¦\n\nb\n");
    assert_eq!(fill("> [!TIP]\n\n> [!TIP]\n> b\n", 0), "> [!TIP]\n> ¦\n\n> [!TIP]\n> b\n");
    assert_eq!(fill("> [!TIP]\n> <!-- n -->\n", 0), "> [!TIP]\n> ¦\n> <!-- n -->\n");
    assert_eq!(fill("x[^a]\n\n[^a]: > [!TIP]\n\nb\n", 1), "x[^a]\n\n[^a]: > [!TIP]\n    > ¦\n\nb\n");
}

#[test]
fn link_addresses_in_an_alert_stay_apart_from_what_is_typed() {
    let fill = |source| fill(source, 1).unwrap();
    assert_eq!(fill("[a]\n\n> [!TIP]\n> [a]: u\n"), "[a]\n\n> [!TIP]\n> ¦\n>\n> [a]: u\n");
    assert_eq!(fill("[a]\n\n> [!TIP]\n>\n> [a]: u\n"), "[a]\n\n> [!TIP]\n> ¦\n>\n> [a]: u\n");
    assert_eq!(fill("[a]\r\n\r\n> [!TIP]\r\n> [a]: u"), "[a]\r\n\r\n> [!TIP]\r\n> ¦\r\n>\r\n> [a]: u");
}

#[test]
fn an_alert_with_text_needs_no_line() {
    for source in ["> [!TIP]\n> a\n", "> [!TIP]\n> - a\n", "> [!TIP]\n> ```\n> a\n> ```\n", "- > [!TIP]\n  > a\n"] {
        assert_eq!(fill(source, 0), None, "{source:?}");
    }
    assert_eq!(fill("> [!TIP]\n> > [!NOTE]\n> > a\n", 0), None);
}

#[test]
fn an_empty_alert_goes_away_from_the_text_beside_it() {
    assert_eq!(backspace("> [!TIP]\n\n¦normal text"), "¦normal text");
    assert_eq!(backspace("> [!TIP]\r\n\r\n¦normal text"), "¦normal text");
    assert_eq!(backspace("a\n\n> [!TIP]\n\n¦b\n"), "a\n\n¦b\n");
    assert_eq!(backspace("a\n\n> [!TIP]\n>\n> \n\n¦b\n"), "a\n\n¦b\n");
    assert_eq!(backspace("a\n> [!TIP]\n\n¦b\n"), "a\n\n¦b\n");
    assert_eq!(delete("a¦\n\n> [!TIP]\n\nb\n"), "a¦\n\nb\n");
    assert_eq!(delete("a¦\n\n> [!TIP]\n"), "a¦\n\n");
    // The rest of an item stays in it.
    assert_eq!(backspace("- > [!TIP]\n\n  ¦b\n"), "- ¦b\n");
    assert_eq!(backspace("- > [!TIP]\r\n  >\r\n\r\n  ¦b\r\n  c\r\n"), "- ¦b\r\n  c\r\n");
    assert_eq!(delete("a¦\n\n1. > [!TIP]\n\n   b\n\n   c\n"), "a¦\n\n1. b\n\n   c\n");
    assert_eq!(backspace("> - > [!TIP]\n>\n>   ¦b\n"), "> - ¦b\n");
    let hidden = "a¦\n\n- > [!TIP]\n\n  <!-- n -->\n\n  b\n";
    assert_eq!(delete(hidden), "a¦\n\n- <!-- n -->\n\n  b\n");
    // But not the text of another quote.
    assert_eq!(delete("a¦\n\n> - > [!TIP]\n\n>   b\n"), "a¦\n\n> - \n\n>   b\n");
    // Whatever it is, and however far in it is.
    let shown = |source: &str| -> Vec<(Kind, usize)> {
        let blocks = parse(source).blocks.into_iter().filter(|block| !matches!(block.kind, Kind::AlertTitle(_)));
        let kind = |kind| match kind {
            Kind::Paragraph(rich) => Kind::Paragraph(Rich { text: rich.text, ..Default::default() }),
            other => other,
        };
        blocks.map(|block| (kind(block.kind), block.containers.len())).collect()
    };
    for source in [
        "a¦\n\n- > [!TIP]\n\n\tb\n",
        "a¦\n\n-\t> [!TIP]\n\n    b\n",
        "a¦\n\n- > [!TIP]\n\n    b\n\n  c\n",
        "a¦\n\n- > [!TIP]\n\n  ---\n\n  b\n",
        "a¦\n\n- > [!TIP]\n\n  [ ] b\n",
        "a¦\n\n- > [!TIP]\n\n      b\n\n  c\n",
        "a¦\n\n- > [!TIP]\n\n  - b\n  - c\n",
        "a¦\n\n- > [!TIP]\n\n  | b |\n  |---|\n",
    ] {
        let out = delete(source);
        assert!(!out.contains("TIP"), "{source:?}: {out:?}");
        assert_eq!(shown(&out.replace('¦', "")), shown(&source.replace('¦', "")), "{source:?}: {out:?}");
    }
    // What isn't shown stays.
    assert_eq!(backspace("> [!TIP]\n> <!-- n -->\n\n¦b\n"), "> <!-- n -->\n\n¦b\n");
    // One with text does too.
    assert_eq!(delete("a¦\n\n> [!TIP]\n> b\n"), "a¦\n\n> [!TIP]\n> b\n");
}

#[test]
fn an_alert_is_found_from_any_of_its_text() {
    let source = "a\n\n> [!TIP]\n> b\n>\n> - c\n> - d\n\n> e\n";
    let doc = parse(source);
    let page = Page { source, blocks: &doc.blocks, syntax: Syntax::default(), eol: "\n" };
    let found = |block: usize| page.alert_of(block).map(|lines| &source[lines]);
    let lines = "> [!TIP]\n> b\n>\n> - c\n> - d";
    assert_eq!([0, 2, 3, 4, 5].map(found), [None, Some(lines), Some(lines), Some(lines), None]);
}

#[test]
fn backspace_at_the_start_takes_the_look_away() {
    assert_eq!(backspace("a\n\n## ¦T ##\n"), "a\n\n¦T\n");
    assert_eq!(backspace("a\n# ¦T\nb\n"), "a\n\n¦T\n\nb\n");
    assert_eq!(backspace("¦T\n===\n"), "¦T\n");
    assert_eq!(backspace("- a\n- ¦b\n- c\n"), "- a\n\n¦b\n\n- c\n");
    assert_eq!(backspace("- a\n- ¦b\n  - c\n    d\n- e\n"), "- a\n\n¦b\n\n- c\n  d\n\n- e\n");
    assert_eq!(backspace("- a\n  - ¦b\n    - c\n"), "- a\n- ¦b\n  - c\n");
    assert_eq!(backspace("1986. ¦b\n"), "¦b\n");
    assert_eq!(backspace("- [ ] ¦b\n"), "¦b\n");
    assert_eq!(backspace("> a\n>\n> ¦b\n> c\n>\n> d\n"), "> a\n>\n¦b\nc\n>\n> d\n");
    assert_eq!(backspace("> ¦b\n"), "¦b\n");
    assert_eq!(backspace("- # ¦T\n"), "- ¦T\n");
    assert_eq!(backspace("-\n  # ¦T\n"), "-\n  ¦T\n");
}

#[test]
fn backspace_and_delete_join_paragraphs() {
    assert_eq!(backspace("a\n\n¦b\n"), "a¦b\n");
    assert_eq!(backspace("a\n\n¦\n\nb\n"), "a¦\n\nb\n");
    assert_eq!(backspace("a\n\n¦\n- b\n"), "a¦\n- b\n");
    assert_eq!(backspace("# T #\n\n¦b\nc\n"), "# T¦b c #\n");
    assert_eq!(backspace("T\n===\n\n¦b\n"), "T¦b\n===\n");
    assert_eq!(backspace("- a\n\n¦b\nc\n"), "- a¦b\n  c\n");
    assert_eq!(backspace("- a\n\n  ¦b\n- c\n"), "- a¦b\n- c\n");
    assert_eq!(backspace("**a**\n\n¦**b**\n"), "**a¦b**\n");
    assert_eq!(backspace("a\n\n---\n\n¦b\n"), "a\n\n\n\n¦b\n");
    // Nothing to join.
    // Nor when the text of an item starts below its mark.
    for text in ["¦a\n", "-\n  ¦b\n", "|a|\n|-|\n\n¦b\n", "```\nx\n```\n¦b\n"] {
        assert_eq!(backspace(text), text);
    }
    assert_eq!(delete("a¦\n\nb\n"), "a¦b\n");
    assert_eq!(delete("a¦\n\n# b\nc\n"), "a¦b\n\nc\n");
    assert_eq!(delete("a¦\n\n- b\n  - c\n- d\n"), "a¦b\n\n- c\n- d\n");
    assert_eq!(delete("- a¦\n- b\n  - c\n- d\n"), "- a¦b\n  - c\n- d\n");
    assert_eq!(delete("- «a\n\nb» [ ] c\n"), "- ¦\\[ ] c\n");
    assert_eq!(delete("   «a\n\nb» `c`\n"), "   ¦`c`\n");
    assert_eq!(delete("  a¦\n\n- b\n  - c\n\n    d\n"), "  a¦b\n\n- c\n\n  d\n");
    assert_eq!(delete("- a¦\n\nb\n\n  c\n"), "- a¦b\n\nc\n");
    assert_eq!(delete("¦\n\n# b\n"), "# ¦b\n");
    assert_eq!(delete("a¦\n\n---\n\nb\n"), "a¦\n\n\n\nb\n");
    assert_eq!(delete("a¦\n"), "a¦\n");
}

#[test]
fn a_selection_can_go_across() {
    assert_eq!(delete("one «two\n\nthree\n\nfo»ur\n"), "one ¦ur\n");
    assert_eq!(delete("**a«b**\n\nc *d»e* f\n"), "**a**¦*e* f\n");
    assert_eq!(delete("a «b\n\n|x|\n|-|\n\n```\ny\n```\n\nc» d\n"), "a ¦ d\n");
    assert_eq!(delete("> a«b\n\nc»d\ne\n"), "> a¦d\n> e\n");
    assert_eq!(delete("a«b\n\n> c»d\n> e\n"), "a¦d\ne\n");
    assert_eq!(delete("# A«b\n\n- c»d\n- e\n"), "# A¦d\n\n- e\n");
    assert_eq!(delete("«a\n\nb»\n\nc\n"), "¦\n\nc\n");
    assert_eq!(delete("«# T\n\na\n\n> b\n\nLast *one*.»\n"), "# ¦\n");
    assert_eq!(act("a«b\n\nc»d\n", |page, from, to| page.replace(from, to, "x")), "ax¦d\n");
}

#[test]
fn tab_moves_items_in_and_out() {
    assert_eq!(indent("- a\n- b¦\n- c\n", true), "- a\n  - b¦\n- c\n");
    assert_eq!(indent("- a\n- b¦\n  - c\n    d\n", true), "- a\n  - b¦\n    - c\n      d\n");
    assert_eq!(indent("1. a\n2. b¦\n", true), "1. a\n   1. b¦\n");
    assert_eq!(indent("1. a\n   1. x\n2. b¦\n", true), "1. a\n   1. x\n   2. b¦\n");
    assert_eq!(indent("> - a\n> - ¦\n", true), "> - a\n>   - ¦\n");
    assert_eq!(indent("- a\n  - b¦\n    - c\n  - d\n", false), "- a\n- b¦\n  - c\n  - d\n");
    assert_eq!(indent("1. a\n   - b¦\n     - c\n", false), "1. a\n2. b¦\n   - c\n");
    assert_eq!(indent("- a\n- «b\n- c»\n", true), "- a\n  - b\n  - c¦\n");
    assert_eq!(indent("- a\n- - [ ] b¦\n", false), "- a\n- - [ ] b¦\n");
    // Nowhere to go.
    // An empty item ends at an empty line, so nothing can go into it.
    for text in ["- a¦\n", "a¦\n", "# a¦\n", "- \n\n- ¦\n", "- a\n-\n  b¦\n"] {
        assert_eq!((indent(text, true), indent(text, false)), (text.into(), text.into()));
    }
}

#[test]
fn a_line_break_stays_in_the_paragraph() {
    let line_break = |marked: &str| act(marked, |page, from, to| page.line_break(from, to));
    assert_eq!(line_break("a¦\n"), "a  \n¦\n");
    assert_eq!(line_break("a¦b\n"), "a  \n¦b\n");
    assert_eq!(line_break("- a¦b\n"), "- a  \n  ¦b\n");
    assert_eq!(line_break("> a¦\r\n"), "> a  \r\n> ¦\r\n");
    assert_eq!(line_break("a  \n¦\n"), "a  \n<br>¦\n");
    assert_eq!(line_break("# a¦\n"), "# a¦\n");
}

#[test]
fn pasting_keeps_paragraphs() {
    assert_eq!(paste("a¦b\n", "x"), "ax¦b\n");
    assert_eq!(paste("a¦b\n", "x\n\ny\n"), "ax\n\ny¦b\n");
    // Without empty lines, each line is a paragraph, as when it comes from another program.
    assert_eq!(paste("¦\n", "x\r\ny\r\n"), "x\n\ny¦\n");
    assert_eq!(paste("> a¦\n", "x\n\ny"), "> ax\n>\n> y¦\n");
    assert_eq!(paste("a¦b\n", "- x\n- y"), "a\n\n- x\n- y¦\n\nb\n");
    assert_eq!(paste("- a¦\n- b\n", "- x\n- y"), "- a\n- x\n- y¦\n- b\n");
    assert_eq!(paste("- a¦b\n  - c\n", "- x\n- y"), "- a\n- x\n- y¦\n- b\n  - c\n");
    assert_eq!(paste("1. ¦a\n", "- x\n- y"), "- x\n- y¦\n1. a\n");
    assert_eq!(paste("**w*¦***w**\n", "q"), "**w**\\*q¦\\*\\*\\***w**\n");
    assert_eq!(paste("¦\n", "# T"), "# T¦\n");
    assert_eq!(paste("# ¦\n", "- x\n- y"), "- x\n- y¦\n");
    assert_eq!(paste("# ¦a\n", "# x\n\ny"), "# x\n\ny¦a\n");
    assert_eq!(paste("- [ ] ¦\n", "# x\n\ny"), "- # x\n\n  y¦\n");
    assert_eq!(paste("¦\n\n  b\n", "- x\n- y"), "- x\n- y¦\n\nb\n");
    assert_eq!(paste("a¦\n\nb\n", "```\ncode"), "a\n\n```\ncode\n```¦\n\nb\n");
    assert_eq!(paste("a\r\n\r\n¦\r\n", "x\n\ny"), "a\r\n\r\nx\r\n\r\ny¦\r\n");
}

#[test]
fn marks_go_across_paragraphs() {
    let bold = |marked: &str| act(marked, |page, from, to| page.toggle_mark(from, to, "**"));
    assert_eq!(bold("a «b\n\n- c\n\nd» e\n"), "a **b**\n\n- **c**\n\n**d¦** e\n");
    assert_eq!(bold("a «**b**\n\n**c**»\n"), "a b\n\nc¦\n");
    assert_eq!(bold("«a **b**\n\nc»\n").replace('¦', ""), "**a b**\n\n**c**\n");
}

#[test]
fn a_wrapped_paragraph_can_become_one_line() {
    let unwrap = |marked: &str| act(marked, |page, from, to| page.unwrap(from.block, to.block));
    assert_eq!(unwrap("> a\n> b  \n> c¦\n"), "> a b c¦\n");
    assert_eq!(unwrap("T\nx¦\n---\n"), "## T x¦\n");
    assert_eq!(unwrap("a¦\n"), "a¦\n");
}

/// Everything that is shown, block by block.
fn shown(blocks: &[Block]) -> Vec<String> {
    let of = |block: &Block| format!("{:?} {}", block.containers.len(), runs(block).join("|"));
    blocks.iter().map(of).collect()
}

#[test]
fn any_key_leaves_other_blocks_alone() {
    let parts = [
        "a",
        "bc ",
        " d",
        "\n",
        "\n\n",
        "\n\n",
        "\n- ",
        "\n  - ",
        "\n1. ",
        "\n> ",
        "\n\n# ",
        "**w**",
        "*x*",
        " `y` ",
        "  \n",
        "é",
        "\n---\n",
        "\n\n|t|\n|-|\n\n",
        "\n\n```\nz\n```\n",
        "- [ ] ",
        "\n   ",
        "[l](u)",
        "\n>\n> ",
        "\n  ",
        "\n- k\n  - m",
        "\n1. k\n   - m\n   - n",
        "\n- k\n\n  m",
    ];
    let mut seed = std::env::var("SEED").ok().and_then(|seed| seed.parse().ok()).unwrap_or(21u32);
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % below
    };
    let mut done = [0; 8];
    let mut failed: Vec<String> = Vec::new();
    for round in 0..60_000 {
        let source: String = (0..12)
            .map(|_| parts[next(parts.len())])
            .collect::<String>()
            .replace('\n', if round % 5 == 0 { "\r\n" } else { "\n" });
        let doc = parse(&source);
        if doc.blocks.is_empty() {
            continue;
        }
        let block = next(doc.blocks.len());
        let (Kind::Paragraph(rich) | Kind::Heading { text: rich, .. }) = &doc.blocks[block].kind else {
            continue;
        };
        if !rich.text.is_empty() && rich.pieces.is_empty() {
            continue;
        }
        // The parser itself reads a few kinds of loose marks differently at the end of the text.
        let target = mdcore::typing::Target::new(&source, &doc.blocks[block], 0, 0, Syntax::default()).unwrap();
        if target.shown(target.raw()).is_none_or(|shown| shown.trim() != rich.text.trim()) {
            continue;
        }
        // Nor does it always agree with itself on whether a mark alone below text is an empty item.
        let is_alone = |line: &str| ["1.", "-", "- [ ]"].iter().any(|mark| line.trim_end().ends_with(mark));
        let texts: Vec<_> = doc.blocks.iter().flat_map(runs).collect();
        let is_indented = |block: &Block| {
            matches!(block.kind, Kind::Code { .. }) && !source[block.src.clone()].trim_start().starts_with("```")
        };
        if doc.blocks.iter().any(is_indented) {
            continue;
        }
        if texts.iter().any(|text| text.split(' ').any(|word| word == "1." || word == "-") || is_alone(text)) {
            continue;
        }
        let eol = if round % 5 == 0 { "\r\n" } else { "\n" };
        let page = Page { source: &source, blocks: &doc.blocks, syntax: Syntax::default(), eol };
        let offset = (0..=next(rich.text.len() + 1)).rev().find(|at| rich.text.is_char_boundary(*at)).unwrap();
        let at = Point { block, offset };
        let key = next(8);
        // The end of a selection, in a block further down.
        let is_text = |block: &usize| {
            let (Kind::Paragraph(rich) | Kind::Heading { text: rich, .. }) = &doc.blocks[*block].kind else {
                return false;
            };
            rich.text.is_empty() || !rich.pieces.is_empty()
        };
        let below = (block + 1..doc.blocks.len()).take(1 + next(4)).rfind(is_text);
        let until = below.map(|block| {
            let text = runs(&doc.blocks[block]).concat();
            let offset = (0..=next(text.len() + 1)).rev().find(|at| text.is_char_boundary(*at)).unwrap();
            Point { block, offset }
        });
        let change = match key {
            0 => page.enter(at, at),
            1 => page.backspace(block),
            2 => page.delete_after(block),
            3 => page.indent(at, at, true),
            4 => page.indent(at, at, false),
            5 => page.line_break(at, at),
            6 => until.and_then(|until| page.replace(at, until, "")),
            _ => page.paste(at, at, ["q", "q\n\nr", "- q\n- r", "q\nr", "# q\n\nr"][next(5)]),
        };
        let Some(change) = change else { continue };
        done[key] += 1;
        let mut out = source.clone();
        out.replace_range(change.range.clone(), &change.text);
        assert!(change.select.end <= out.len() && out.is_char_boundary(change.select.end), "{source:?} {change:?}");
        let after = parse_open(&out, Syntax::default(), open_place(&out, change.select.end)).blocks;
        let letters = |blocks: &[Block]| {
            let all: String = blocks.iter().flat_map(runs).collect();
            all.chars().filter(|c| !c.is_whitespace()).collect::<String>()
        };
        let why = || format!("{key} at {at:?}\n{source:?}\n{out:?}\n{:#?}\n{:#?}", shown(&doc.blocks), shown(&after));
        let (mut wanted, mut shown_now) = (letters(&doc.blocks), letters(&after));
        if key == 6 {
            let until = until.unwrap();
            let mut kept = doc.blocks[..block].to_vec();
            let start = letters(&kept).len();
            kept.push(doc.blocks[block].clone());
            let old = runs(&doc.blocks[block]).concat();
            let last = runs(&doc.blocks[until.block]).concat();
            let strip = |text: &str| text.chars().filter(|c| !c.is_whitespace()).collect::<String>();
            wanted.truncate(start);
            wanted += &strip(&old[..at.offset]);
            wanted += &strip(&last[until.offset..]);
            wanted += &letters(&doc.blocks[until.block + 1..]);
        } else if key == 7 {
            shown_now.retain(|c| !matches!(c, 'q' | 'r'));
        }
        let mut is_right = wanted == shown_now;
        // Blocks further away look the same, except that items can be at another level.
        let texts = |blocks: &[Block]| blocks.iter().map(|block| runs(block).join("|")).collect::<Vec<_>>();
        let (old, new) = (texts(&doc.blocks), texts(&after));
        let before = block.saturating_sub(1).min(new.len());
        is_right &= old[..before] == new[..before];
        let last = if key == 6 { until.unwrap().block } else { block };
        let rest = (old.len() - last).saturating_sub(2).min(new.len());
        is_right &= old[old.len() - rest..] == new[new.len() - rest..];
        if !is_right {
            failed.push(why());
        }
    }
    failed.sort_by_key(String::len);
    assert!(failed.is_empty(), "{} failed\n{}", failed.len(), failed[..failed.len().min(8)].join("\n\n"));
    assert!(done.iter().all(|count| *count > 200), "{done:?}");
}

#[test]
fn what_is_not_shown_stays() {
    assert_eq!(backspace("See [r].\n\n[r]: http://x.y\n\n¦Two.\n"), "See [r].¦Two.\n\n[r]: http://x.y\n");
    assert_eq!(delete("One.¦\n\n<!-- a\n\n  note -->\n\nTwo.\nx\n"), "One.¦Two.\nx\n\n<!-- a\n\n  note -->\n");
    assert_eq!(delete("a\n\n¦\n\n<!-- n -->\n\nTwo.\n").replace('¦', "").trim_end(), "a\n\n\n<!-- n -->\n\nTwo.");
    assert_eq!(delete("> a¦\n>\n> [r]: u\n>\n> b [r]\n>\n> c\n"), "> a¦b [r]\n>\n> [r]: u\n>\n> c\n");
    assert_eq!(delete("a «b\n\n<!-- n -->\n\nc» d\n"), "a ¦ d\n\n<!-- n -->\n");
    assert_eq!(backspace("> [!TIP]\n> ¦a\n>\n> <!-- n -->\n>\n> b\n"), "¦a\n\n> [!TIP]\n> <!-- n -->\n>\n> b\n");
    // Marks of lists are not something hidden.
    assert_eq!(delete("a «x\n\n-\n  b» c\n"), "a ¦ c\n");
}

#[test]
fn footnotes_have_four_spaces() {
    assert_eq!(enter("a[^note]\n\n[^note]: about it¦\n"), "a[^note]\n\n[^note]: about it\n\n    ¦\n");
    assert_eq!(enter("a[^1]\n\n[^1]: about ¦it\n"), "a[^1]\n\n[^1]: about\n\n    ¦it\n");
}

#[test]
fn enter_near_a_line_break() {
    assert_eq!(enter("- one¦\\\n  two\n"), "- one\n- ¦two\n");
    assert_eq!(enter("the¦<br>\nend\n"), "the\n\n¦end\n");
    assert_eq!(enter("one¦\\\ntwo\n"), "one\n\n¦two\n");
}

#[test]
fn enter_keeps_links_next_to_loose_marks() {
    assert_eq!(enter("5 *¦ 3. [link](u)\n"), "5 *\n\n¦3\\. [link](u)\n");
}

#[test]
fn enter_over_an_underlined_heading_leaves_no_line() {
    assert_eq!(enter("«Title»\n---\n\nb\n"), "¦\n\nb\n");
    assert_eq!(delete("«Title\n---\n\nb»\n"), "¦\n");
    assert_eq!(enter("# Tit¦le\t\n"), "# Tit\n\n¦le\n");
}

#[test]
fn copied_markdown_keeps_its_marks() {
    let copy = |marked: &str| {
        let (source, selection) = read(marked);
        let doc = parse(&source);
        let find = |byte| {
            let at = cells::find(&source, &doc.blocks, byte, Syntax::default()).unwrap();
            Point { block: at.block, offset: at.offset }
        };
        let page = Page { source: &source, blocks: &doc.blocks, syntax: Syntax::default(), eol: "\n" };
        page.markdown(find(selection.start), find(selection.end)).unwrap()
    };
    assert_eq!(copy("«One **bold** and [link](http://x.y) with 2 \\* 3.»\n"), "One **bold** and [link](http://x.y) with 2 \\* 3.");
    assert_eq!(copy("a **b«ol»d** c\n"), "**ol**");
    assert_eq!(copy("«a\n\n- b\n- c»d\n"), "a\n\n- b\n- c");
    assert_eq!(copy("x\n\n- «a\n- b»\n"), "- a\n- b");
    assert_eq!(copy("- x\n  - «a\n  - b»\n"), "- a\n- b");
    assert_eq!(copy("x «y\n\n# T»\n"), "y\n\n# T");
}

#[test]
fn references_stay_references() {
    let below = "\n\n[r]: http://x.y\n\n[^n]: about\n";
    let with = |text: &str| format!("{text}{below}");
    assert_eq!(enter(&with("See [r] and [t][r] and a[^n], th¦en.")), with("See [r] and [t][r] and a[^n], th\n\n¦en."));
    assert_eq!(enter(&with("th¦en a[^n] and [r].")), with("th\n\n¦en a[^n] and [r]."));
    assert_eq!(backspace(&with("a [r]\n\n¦b[^n] c")), with("a [r]¦b[^n] c"));
    assert_eq!(delete(&with("a [r] «x\n\ny» b[^n] c")), with("a [r] ¦ b[^n] c"));
}

#[test]
fn text_does_not_touch_the_mark_of_an_item() {
    assert_eq!(delete("-«\n- a» b\n"), "- ¦ b\n".replace("¦ ", "¦"));
    assert_eq!(delete("1.«\n\nx»y\n"), "1. ¦y\n");
}

#[test]
fn a_sign_over_paragraphs_is_text() {
    let put = |marked: &str, new: &str| act(marked, |page, from, to| page.replace(from, to, new));
    assert_eq!(put("a«b\n\nx [li»nk](u)\n", "!"), "a\\!¦[nk](u)\n");
    assert_eq!(put("a«b\n\nx» &amp; y\n", "\\"), "a\\¦ &amp; y\n");
    assert_eq!(put("a«b\n\nx»&amp; y\n", "\\"), "a\\\\¦&amp; y\n");
    assert_eq!(put("\\«\n\nx»y\n", "#"), "\\\\#¦y\n");
}

#[test]
fn a_line_break_alone_is_not_text() {
    assert_eq!(enter("- a\n- ¦<br>\n"), "- a\n\n¦\n");
    assert_eq!(enter("<br>¦é\n").replace('¦', ""), "\n\né\n");
}

#[test]
fn a_footnote_without_text_does_no_harm() {
    assert_eq!(delete("a[^1]¦\n\n[^1]: \n").replace('¦', "").trim_end(), "a[^1]");
}

#[test]
fn a_backslash_over_lines_is_text() {
    let put = |marked: &str, new: &str| act(marked, |page, from, to| page.replace(from, to, new));
    assert_eq!(put("a\n«b\n\nx [li»nk](u)\n", "\\").matches("\\\\").count(), 1);
}

#[test]
fn the_caret_stays_below_a_heading() {
    for source in ["# Title\n two\n", "# T\n \\- 1", "- a\n two\n"] {
        let doc = parse(source);
        let at = source.find("\n ").unwrap() + 1;
        let found = cells::find(source, &doc.blocks, at, Syntax::default());
        assert!(found.is_some_and(|found| found.block == doc.blocks.len() - 1), "{source:?} {found:?}");
    }
}

#[test]
fn code_joins_code() {
    assert_eq!(delete("`y«` b\n\na»  \n `y`\n"), "`y¦y`\n");
}
