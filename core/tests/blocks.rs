use mdcore::blocks::*;
use mdcore::model::{Container, Kind, Marker, Syntax, parse};

#[test]
fn headings_replace_each_other_and_toggle_off() {
    assert_eq!(set_heading("title", 2), "## title");
    assert_eq!(set_heading("# title", 3), "### title");
    assert_eq!(set_heading("### title", 3), "title");
    assert_eq!(set_heading("### title", 0), "title");
    assert_eq!(set_heading("#tag", 1), "# #tag");
}

#[test]
fn every_selected_line_becomes_a_heading() {
    assert_eq!(set_heading("a\r\n\r\n# b\r\n", 2), "## a\r\n\r\n## b\r\n");
    assert_eq!(set_heading("## a\n## b", 2), "a\nb");
    assert_eq!(set_heading("- a\n  1. b\n- [x] c", 3), "### a\n### b\n### c");
    assert_eq!(set_heading("> a", 1), "> # a");
    assert_eq!(set_heading("- a\n## b", 0), "a\nb");
    assert_eq!(set_heading("", 1), "# ");
}

#[test]
fn text_becomes_a_list_and_back() {
    assert_eq!(set_list("a\r\n\r\nb", List::Bullets, ListStyle::default()), "- a\r\n\r\n- b");
    assert_eq!(set_list("- a\n\n* b\n", List::Bullets, ListStyle::default()), "a\n\nb\n");
    assert_eq!(set_list("- a\nb", List::Bullets, ListStyle::default()), "- a\n- b");
    assert_eq!(set_list("a\nb\nc", List::Numbers, ListStyle::default()), "1. a\n2. b\n3. c");
    assert_eq!(set_list("3. a\n4) b", List::Numbers, ListStyle::default()), "a\nb");
    assert_eq!(set_list("a\nb", List::Tasks, ListStyle::default()), "- [ ] a\n- [ ] b");
    assert_eq!(set_list("- [ ] a\n- [x] b", List::Tasks, ListStyle::default()), "a\nb");
    assert_eq!(set_list("", List::Numbers, ListStyle::default()), "1. ");
    assert_eq!(set_list("", List::Tasks, ListStyle::default()), "- [ ] ");
}

#[test]
fn lists_and_headings_turn_into_each_other() {
    assert_eq!(set_list("1. a\n2. b", List::Bullets, ListStyle::default()), "- a\n- b");
    assert_eq!(set_list("- a\n- b", List::Numbers, ListStyle::default()), "1. a\n2. b");
    assert_eq!(set_list("- [x] a\n- b", List::Tasks, ListStyle::default()), "- [x] a\n- [ ] b");
    assert_eq!(set_list("- [x] a\n- [ ] b", List::Bullets, ListStyle::default()), "- a\n- b");
    assert_eq!(set_list("## a\ntext", List::Bullets, ListStyle::default()), "- a\n- text");
    assert_eq!(set_list("> a\n> b", List::Numbers, ListStyle::default()), "> 1. a\n> 2. b");
}

#[test]
fn nested_lists_stay_nested() {
    let numbers = set_list("- a\n  - b\n  - c\n    - d\n- e", List::Numbers, ListStyle::default());
    assert_eq!(numbers, "1. a\n   1. b\n   2. c\n      1. d\n2. e");
    let depths: Vec<_> = parse(&numbers).blocks.iter().map(|block| block.containers.len()).collect();
    assert_eq!(depths, [1, 2, 2, 3, 1]);
    assert_eq!(set_list("1. a\n    1. b", List::Bullets, ListStyle::default()), "- a\n    - b");
    // Further lines of an item are not items.
    assert_eq!(set_list("- a\n  more\n- b", List::Numbers, ListStyle::default()), "1. a\n   more\n2. b");
}

#[test]
fn a_code_block_is_put_around_lines_and_taken_off() {
    assert_eq!(toggle_code_block("a\r\nb", "\r\n", "", None), ("```\r\na\r\nb\r\n```".into(), 3));
    assert_eq!(toggle_code_block("```rust\na\n```", "\n", "", None), ("a".into(), 0));
    assert_eq!(toggle_code_block("~~~\na\n~~~", "\n", "", None).0, "a");
    // The caret goes inside an empty block, and after the opening marks otherwise.
    assert_eq!(toggle_code_block("", "\n", "", None), ("```\n\n```".into(), 4));
    // Marks in the text must not end the block.
    assert_eq!(toggle_code_block("a\n```\nb", "\n", "", None).0, "````\na\n```\nb\n````");
    assert_eq!(toggle_code_block("```", "\n", "", None).0, "````\n```\n````");
}

#[test]
fn a_code_block_stays_in_its_quote() {
    // `¦` is where the caret goes.
    let toggle = |lines: &str, lang: &str| {
        let eol = if lines.contains("\r\n") { "\r\n" } else { "\n" };
        let (mut out, caret) = toggle_code_block(lines, eol, lang, None);
        out.insert(caret, '¦');
        out
    };
    assert_eq!(toggle("> a", ""), "> ```¦\n> a\n> ```");
    assert_eq!(toggle("> a\r\n>\r\n> b", "rust"), "> ```rust¦\r\n> a\r\n>\r\n> b\r\n> ```");
    assert_eq!(toggle("> > a", ""), "> > ```¦\n> > a\n> > ```");
    assert_eq!(toggle(">a", ""), ">```¦\n>a\n>```");
    assert_eq!(toggle("  > a", ""), "  > ```¦\n  > a\n  > ```");
    // A quote in the quote is a part of the code.
    assert_eq!(toggle("> a\n> > b", ""), "> ```¦\n> a\n> > b\n> ```");
    assert_eq!(toggle("> ", "rust"), "> ```rust\n> ¦\n> ```");
    assert_eq!(toggle(">", ""), "> ```\n> ¦\n> ```");
    assert_eq!(toggle("> ```\n> b", ""), "> ````¦\n> ```\n> b\n> ````");
    // And off again.
    assert_eq!(toggle("> ```rust\n> a\n>\n> b\n> ```", ""), "> ¦a\n>\n> b");
    assert_eq!(toggle("> > ~~~\r\n> > a\r\n> > ~~~", ""), "> > ¦a");
    assert_eq!(toggle("> ```\n> ```", ""), "> ¦");
    // Lines that aren't all in the quote are only text.
    assert_eq!(toggle("> a\nb", ""), "```¦\n> a\nb\n```");
    for lines in ["> a", "> [!TIP]\n> a", "- b\n\n  > a", "- b\n  - c\n\n    > a"] {
        let start = lines.rfind('\n').map_or(0, |at| at + 1);
        let quotes = quotes_around(lines, start..lines.len(), Syntax::default());
        let out = format!("{}{}", &lines[..start], toggle_code_block(&lines[start..], "\n", "", quotes).0);
        let blocks = parse(&out).blocks;
        let last = blocks.last().unwrap();
        assert!(matches!(&last.kind, Kind::Code { text, .. } if text == "a"), "{out:?}: {:?}", last.kind);
        assert_eq!(last.containers, parse(lines).blocks.last().unwrap().containers, "{out:?}");
    }
}

/// Makes an alert of the lines with the caret, which is `¦`.
fn alert(marked: &str, label: &str) -> String {
    let caret = marked.find('¦').unwrap();
    let text = marked.replace('¦', "");
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let start = text[..caret].rfind('\n').map_or(0, |at| at + 1);
    let end = text[caret..].find(['\r', '\n']).map_or(text.len(), |at| at + caret);
    let change = make_alert(&text, start..end, caret..caret, label, eol);
    let mut out = text;
    out.replace_range(change.range, &change.text);
    out.insert(change.select.start, '¦');
    out
}

#[test]
fn a_new_alert_is_apart_from_what_is_around_it() {
    assert_eq!(alert("¦", "TIP"), "> [!TIP]\n> ¦");
    assert_eq!(alert("a\n\n¦", "TIP"), "a\n\n> [!TIP]\n> ¦");
    assert_eq!(alert("> [!NOTE]\n> a\n¦", "TIP"), "> [!NOTE]\n> a\n\n> [!TIP]\n> ¦");
    assert_eq!(alert("> [!NOTE]\r\n> a\r\n>\r\n¦", "TIP"), "> [!NOTE]\r\n> a\r\n>\r\n\r\n> [!TIP]\r\n> ¦");
    assert_eq!(alert("¦\n> [!NOTE]\n> a", "TIP"), "> [!TIP]\n> ¦\n\n> [!NOTE]\n> a");
    assert_eq!(alert("b¦c\ntext", "TIP"), "> [!TIP]\n> b¦c\n\ntext");
    assert_eq!(alert("b¦\n\ntext", "TIP"), "> [!TIP]\n> b¦\n\ntext");
}

#[test]
fn all_of_a_quote_changes_with_the_caret_anywhere_in_it() {
    assert_eq!(alert("x\n\n> [!NOTE]\n> a¦b\n> c\n\ny", "TIP"), "x\n\n> [!TIP]\n> a¦b\n> c\n\ny");
    assert_eq!(alert("> [!NOTE]\r\n> a\r\n> ¦", "TIP"), "> [!TIP]\r\n> a\r\n> ¦");
    assert_eq!(alert("> a\n> b¦\n> c", "TIP"), "> [!TIP]\n> a\n> b¦\n> c");
    assert_eq!(alert("> [!TIP]\n> a¦b\n>\n> c\n", "TIP"), "a¦b\n\nc\n");
    assert_eq!(alert("> [!NO¦TE]\n> a", "TIP"), "> [!T¦IP]\n> a");
}

#[test]
fn alerts_wrap_change_and_come_off() {
    assert_eq!(set_alert("a\r\n\r\nb", "TIP", "\r\n"), "> [!TIP]\r\n> a\r\n>\r\n> b");
    assert_eq!(set_alert("> a", "NOTE", "\n"), "> [!NOTE]\n> a");
    assert_eq!(set_alert("> [!NOTE]\n> a", "WARNING", "\n"), "> [!WARNING]\n> a");
    assert_eq!(set_alert("> [!note]\n> a\n>\n> b", "NOTE", "\n"), "a\n\nb");
    assert_eq!(set_alert("", "NOTE", "\n"), "> [!NOTE]\n> ");
    assert_eq!(remove_alert("> [!NOTE]\r\n> a\r\n>\r\n> - b", "\r\n"), "a\r\n\r\n- b");
    assert!(matches!(parse(&set_alert("a", "CAUTION", "\n")).blocks[0].kind, Kind::AlertTitle(_)));
}

#[test]
fn blocks_get_empty_lines_around_them() {
    // Previous line, current line, next line.
    assert_eq!(place("", "text", None, "---", "\n"), ("text\n\n---".into(), 6));
    assert_eq!(place("", "text", Some("more"), "---", "\r\n"), ("text\r\n\r\n---\r\n".into(), 8));
    assert_eq!(place("above", "", Some(""), "---", "\n"), ("\n---".into(), 1));
    assert_eq!(place("", "  ", None, "---", "\n"), ("---".into(), 0));
    // Right under text, `---` would turn that text into a heading.
    let (text, _) = place("", "text", None, "---", "\n");
    assert!(matches!(parse(&text).blocks[1].kind, Kind::Rule));
}

#[test]
fn the_new_table_is_a_table() {
    assert_eq!(new_table(1, 1, "\r\n"), "| Column 1 |\r\n| -------- |");
    assert_eq!(
        new_table(3, 2, "\n"),
        "| Column 1 | Column 2 | Column 3 |\n| -------- | -------- | -------- |\n|          |          |          |",
    );
    // The names stay below each other with two digits too.
    let wide = new_table(10, 2, "\n");
    let length = wide.lines().next().unwrap().len();
    assert!(wide.contains("| Column 10 |\n") && wide.lines().all(|line| line.len() == length));
    let table = new_table(2, 3, "\n");
    let doc = parse(&table);
    assert!(matches!(&doc.blocks[0].kind, Kind::Table { align, rows } if align.len() == 2 && rows.len() == 3));
    assert_eq!(&table[TABLE_TITLE], "Column 1");
}

#[test]
fn footnotes_are_numbered_and_collected_at_the_end() {
    assert_eq!(next_footnote("text"), 1);
    assert_eq!(next_footnote("a[^1] b[^7] c[^x]\n\n[^1]: one"), 8);
    assert_eq!(footnote_gap("text[^1]", "\r\n"), "\r\n\r\n");
    assert_eq!(footnote_gap("text[^1]\n", "\n"), "\n");
    assert_eq!(footnote_gap("text[^1]\n\n\n", "\n"), "");
    assert_eq!(footnote_gap("a[^2]\n\n[^1]: one", "\n"), "\n");
    let doc = parse("a[^1]\n\n[^1]: note");
    let is_note = |container: &Container| matches!(container, Container::Item { marker: Some(Marker::Footnote(_)) });
    assert!(doc.blocks.iter().any(|block| block.containers.iter().any(is_note)));
}

#[test]
fn new_lists_use_the_chosen_marks() {
    let style = ListStyle { bullet: '*', number: ')' };
    assert_eq!(set_list("a\nb", List::Bullets, style), "* a\n* b");
    assert_eq!(set_list("a\nb", List::Numbers, style), "1) a\n2) b");
    assert_eq!(set_list("a", List::Tasks, style), "* [ ] a");
    // Any mark counts as a list when turning it off.
    assert_eq!(set_list("- a\n+ b", List::Bullets, style), "a\nb");
    assert_eq!(set_list("- [x] a\nb", List::Tasks, style), "- [x] a\n* [ ] b");
}

#[test]
fn a_quote_mark_in_code_is_not_a_quote() {
    let toggle = |source: &str| {
        let quotes = quotes_around(source, 0..source.len(), Syntax::default());
        toggle_code_block(source, "\n", "", quotes).0
    };
    assert_eq!(toggle("    > a"), "```\n    > a\n```");
    assert_eq!(toggle(">     > a"), "> ```\n>     > a\n> ```");
    let around = |source: &str, start| quotes_around(source, start..source.len(), Syntax::default());
    assert_eq!(quotes_around("> a\n>\n> b", 4..5, Syntax::default()), None);
    assert_eq!([around("- >\n  > ", 4), around("-\n  >", 2)], [None, None]);
    assert_eq!(around("```\ra\r```\r\r> b", 11), Some(1));
}

#[test]
fn marks_in_lines_that_end_in_another_way_count_too() {
    assert_eq!(toggle_code_block("a\n```\nb", "\r\n", "", None).0, "````\r\na\n```\nb\r\n````");
    assert_eq!(toggle_code_block("> a\nb", "\r\n", "", None).0, "```\r\n> a\nb\r\n```");
}

#[test]
fn new_code_blocks_get_the_default_language() {
    assert_eq!(toggle_code_block("a", "\n", "rust", None), ("```rust\na\n```".into(), 7));
    assert_eq!(toggle_code_block("", "\n", "rust", None), ("```rust\n\n```".into(), 8));
    assert_eq!(toggle_code_block("```rust\na\n```", "\n", "python", None).0, "a");
}
