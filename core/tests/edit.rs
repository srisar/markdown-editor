use mdcore::edit::*;

fn cont(s: &str) -> Enter {
    Enter::Continue(s.into())
}

#[test]
fn enter_continues_lists_and_quotes() {
    assert_eq!(enter("- a", ""), cont("- "));
    assert_eq!(enter("  * a", " b"), cont("  * "));
    assert_eq!(enter("9. a", ""), cont("10. "));
    assert_eq!(enter("1) a", ""), cont("2) "));
    assert_eq!(enter("- [x] done", ""), cont("- [ ] "));
    assert_eq!(enter("> - a", ""), cont("> - "));
    assert_eq!(enter("> a", ""), cont("> "));
}

#[test]
fn enter_on_an_empty_item_ends_the_list() {
    assert_eq!(enter("- ", ""), Enter::EndList(2));
    assert_eq!(enter("  1. ", ""), Enter::EndList(5));
    assert_eq!(enter("- [ ] ", ""), Enter::EndList(6));
}

#[test]
fn enter_is_plain_elsewhere() {
    assert_eq!(enter("text", ""), Enter::Plain);
    assert_eq!(enter("-not a list", ""), Enter::Plain);
    assert_eq!(enter("", "- a"), Enter::Plain);
    assert_eq!(enter("-", " a"), Enter::Plain);
    assert_eq!(enter("- ", "a"), cont("- "));
    assert_eq!(enter("---", ""), Enter::Plain);
    assert_eq!(enter("99999999999999999999. a", ""), Enter::Plain);
}

fn toggled(text: &str, sel: std::ops::Range<usize>, mark: &str) -> (String, String) {
    let c = toggle_mark(text, sel, mark);
    let mut out = text.to_string();
    out.replace_range(c.range, &c.text);
    let selected = out[c.select].to_string();
    (out, selected)
}

#[test]
fn marks_wrap_the_selection_and_come_off_again() {
    assert_eq!(toggled("a bc d", 2..4, "**"), ("a **bc** d".into(), "bc".into()));
    assert_eq!(toggled("a **bc** d", 4..6, "**"), ("a bc d".into(), "bc".into()));
    assert_eq!(toggled("a **bc** d", 2..8, "**"), ("a bc d".into(), "bc".into()));
}

#[test]
fn marks_use_the_word_at_the_caret() {
    assert_eq!(toggled("say héllo now", 7..7, "*"), ("say *héllo* now".into(), "héllo".into()));
    assert_eq!(toggled("a  b", 2..2, "`"), ("a `` b".into(), "".into()));
}

#[test]
fn italic_does_not_eat_bold() {
    assert_eq!(toggled("**bc**", 2..4, "*"), ("***bc***".into(), "bc".into()));
    assert_eq!(toggled("***bc***", 3..5, "*"), ("**bc**".into(), "bc".into()));
}

#[test]
fn headings_replace_each_other_and_toggle_off() {
    assert_eq!(set_heading("title", 2), "## title");
    assert_eq!(set_heading("# title", 3), "### title");
    assert_eq!(set_heading("### title", 3), "title");
    assert_eq!(set_heading("### title", 0), "title");
    assert_eq!(set_heading("#tag", 1), "# #tag");
}

#[test]
fn prefixes_toggle_for_all_lines_and_skip_blank_ones() {
    assert_eq!(toggle_prefix("a\r\n\r\nb", "- "), "- a\r\n\r\n- b");
    assert_eq!(toggle_prefix("- a\n\n- b\n", "- "), "a\n\nb\n");
    assert_eq!(toggle_prefix("- a\nb", "> "), "> - a\n> b");
    assert_eq!(toggle_prefix("- a\nb", "- "), "- a\n- b");
    assert_eq!(toggle_prefix("", "- "), "- ");
}
