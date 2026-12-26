use mdcore::model::*;

fn blocks(src: &str) -> Vec<Block> {
    parse(src).blocks
}
fn para(b: &Block) -> &Rich {
    match &b.kind {
        Kind::Paragraph(r) => r,
        Kind::Heading { text, .. } => text,
        other => panic!("not text: {other:?}"),
    }
}
/// Spans as (text, style, link) so expectations read like the document.
fn spans(r: &Rich) -> Vec<(&str, Style, Option<&str>)> {
    r.spans.iter().map(|s| (&r.text[s.range.clone()], s.style, s.link.as_deref())).collect()
}
fn marker(b: &Block) -> Option<&Marker> {
    match b.containers.last() {
        Some(Container::Item { marker }) => marker.as_ref(),
        _ => None,
    }
}

#[test]
fn soft_breaks_become_spaces_and_hard_breaks_newlines() {
    let b = blocks("one\ntwo  \nthree");
    assert_eq!(b.len(), 1);
    assert_eq!(para(&b[0]).text, "one two\nthree");
}

#[test]
fn nested_inline_styles_combine() {
    let b = blocks("a **b *c*** ~~d~~ `e`");
    let r = para(&b[0]);
    assert_eq!(r.text, "a b c d e");
    assert_eq!(
        spans(r),
        vec![
            ("b ", Style::BOLD, None),
            ("c", Style::BOLD | Style::ITALIC, None),
            ("d", Style::STRIKE, None),
            ("e", Style::CODE, None),
        ]
    );
}

#[test]
fn links_carry_their_target() {
    let b = blocks("see [the **docs**](https://x.y/z)");
    assert_eq!(
        spans(para(&b[0])),
        vec![
            ("the ", Style::default(), Some("https://x.y/z")),
            ("docs", Style::BOLD, Some("https://x.y/z")),
        ]
    );
}

#[test]
fn bare_urls_are_linked_without_trailing_punctuation() {
    let b = blocks("go to https://x.y/a_b_c, or (http://q.r).");
    assert_eq!(
        spans(para(&b[0])),
        vec![
            ("https://x.y/a_b_c", Style::default(), Some("https://x.y/a_b_c")),
            ("http://q.r", Style::default(), Some("http://q.r")),
        ]
    );
}

#[test]
fn urls_inside_code_are_not_linked() {
    let b = blocks("`https://x.y`");
    assert_eq!(spans(para(&b[0])), vec![("https://x.y", Style::CODE, None)]);
}

#[test]
fn headings_have_github_style_unique_slugs() {
    let b = blocks("# Hello, World!\n\n## Hello World\n\nSet\n---");
    let got: Vec<_> = b
        .iter()
        .map(|b| match &b.kind {
            Kind::Heading { level, slug, .. } => (*level, slug.as_str()),
            _ => panic!(),
        })
        .collect();
    assert_eq!(got, vec![(1, "hello-world"), (2, "hello-world-1"), (2, "set")]);
}

#[test]
fn list_markers_appear_only_on_the_first_block_of_an_item() {
    let b = blocks("3. a\n\n   more\n4. b");
    assert_eq!(b.len(), 3);
    assert_eq!(marker(&b[0]), Some(&Marker::Number(3)));
    assert_eq!(marker(&b[1]), None);
    assert_eq!(marker(&b[2]), Some(&Marker::Number(4)));
    assert_eq!(b[1].containers.len(), 1);
}

#[test]
fn nested_tight_lists_flatten_with_their_depth() {
    let b = blocks("- a\n  - b\n- [x] c\n- [ ] d");
    let got: Vec<_> = b.iter().map(|b| (para(b).text.as_str(), b.containers.len(), b.tight)).collect();
    assert_eq!(got, vec![("a", 1, true), ("b", 2, true), ("c", 1, true), ("d", 1, true)]);
    assert_eq!(marker(&b[2]), Some(&Marker::Task(true)));
    assert_eq!(marker(&b[3]), Some(&Marker::Task(false)));
}

#[test]
fn empty_list_items_still_show_a_marker() {
    let b = blocks("- a\n-\n- c");
    assert_eq!(b.len(), 3);
    assert_eq!(marker(&b[1]), Some(&Marker::Bullet));
    assert_eq!(para(&b[1]).text, "");
}

#[test]
fn quotes_nest() {
    let b = blocks("> a\n>> b");
    assert_eq!(b[0].containers, vec![Container::Quote(None)]);
    assert_eq!(b[1].containers, vec![Container::Quote(None), Container::Quote(None)]);
}

#[test]
fn github_alerts_get_a_title_block() {
    let b = blocks("> [!WARNING]\n> careful");
    assert_eq!(b[0].kind, Kind::AlertTitle(Alert::Warning));
    assert_eq!(b[1].containers, vec![Container::Quote(Some(Alert::Warning))]);
    assert_eq!(para(&b[1]).text, "careful");
}

#[test]
fn fenced_code_keeps_language_and_exact_text() {
    let b = blocks("```rust ignore\nfn a() {}\n\n  b\n```");
    assert_eq!(
        b[0].kind,
        Kind::Code { lang: "rust".into(), text: "fn a() {}\n\n  b".into(), first: true, last: true, line: 1, digits: 1,
            lines: Some(vec![CodeLine { at: 15, extra: 0 }, CodeLine { at: 25, extra: 0 }, CodeLine { at: 26, extra: 0 }]) }
    );
}

#[test]
fn crlf_code_has_no_stray_carriage_returns() {
    let b = blocks("```\r\na\r\nb\r\n```\r\n");
    assert!(matches!(&b[0].kind, Kind::Code { text, .. } if text == "a\nb"), "{:?}", b[0].kind);
}

#[test]
fn long_code_is_split_without_losing_lines() {
    let body: Vec<String> = (0..CODE_CHUNK_LINES * 2 + 5).map(|i| format!("line {i}")).collect();
    let src = format!("```\n{}\n```", body.join("\n"));
    let b = blocks(&src);
    assert_eq!(b.len(), 3);
    let mut texts = vec![];
    let mut ends = vec![];
    for b in &b {
        let Kind::Code { text, first, last, .. } = &b.kind else { panic!() };
        texts.push(text.clone());
        ends.push((*first, *last));
    }
    assert_eq!(texts.join("\n"), body.join("\n"));
    assert_eq!(ends, vec![(true, false), (false, false), (false, true)]);
    assert!(b[0].src.start < b[1].src.start && b[1].src.start < b[2].src.start);
    assert!(b[2].src.end <= src.len());
}

#[test]
fn tables_keep_alignment_and_header_first() {
    let b = blocks("|a|b|c|\n|:-|:-:|-:|\n|1|**2**|3|");
    let Kind::Table { align, rows } = &b[0].kind else { panic!() };
    assert_eq!(align, &vec![Align::Left, Align::Center, Align::Right]);
    let text: Vec<Vec<&str>> = rows.iter().map(|r| r.iter().map(|c| c.rich.text.as_str()).collect()).collect();
    assert_eq!(text, vec![vec!["a", "b", "c"], vec!["1", "2", "3"]]);
    assert_eq!(spans(&rows[1][1].rich), vec![("2", Style::BOLD, None)]);
}

#[test]
fn images_leave_a_placeholder_in_the_text() {
    let b = blocks("hi ![a *cat*](cat.png) there");
    let r = para(&b[0]);
    assert_eq!(r.text, format!("hi {IMAGE_CHAR} there"));
    assert_eq!(r.images, vec![Image { at: 3, src: "cat.png".into(), alt: "a cat".into() }]);
}

#[test]
fn html_shows_its_content_not_its_tags() {
    let b = blocks("<div align=\"center\">\n  <img src='l.png' alt=\"Logo\">\n  <h1>Big &amp; bold</h1>\n</div>\n\nx<br>y <b>z</b>");
    let r = para(&b[0]);
    assert_eq!(r.text, format!("{IMAGE_CHAR}\nBig & bold"));
    assert_eq!(r.images[0].src, "l.png");
    assert_eq!(r.images[0].alt, "Logo");
    let r = para(&b[1]);
    assert_eq!(r.text, "x\ny z");
    assert_eq!(spans(r), vec![("z", Style::BOLD, None)]);
}

#[test]
fn html_comments_and_scripts_show_nothing() {
    assert_eq!(blocks("<!-- secret -->\n\n<script>alert(1)</script>\n"), vec![]);
}

#[test]
fn footnotes_link_to_their_definition() {
    let b = blocks("a[^n]\n\n[^n]: note");
    assert_eq!(spans(para(&b[0])), vec![("n", Style::SUP, Some("#fn-n"))]);
    assert_eq!(marker(&b[1]), Some(&Marker::Footnote("n".into())));
    assert_eq!(para(&b[1]).text, "note");
}

#[test]
fn front_matter_is_shown_as_yaml() {
    let b = blocks("---\ntitle: x\n---\n\nbody");
    assert!(matches!(&b[0].kind, Kind::Code { lang, text, .. } if lang == "yaml" && text == "title: x"));
    assert_eq!(para(&b[1]).text, "body");
}

#[test]
fn source_ranges_point_at_the_block() {
    let src = "# t\n\npara\n\n- item\n";
    let b = blocks(src);
    let got: Vec<_> = b.iter().map(|b| src[b.src.clone()].trim()).collect();
    assert_eq!(got, vec!["# t", "para", "item"]);
}

#[test]
fn words_ignore_bare_punctuation() {
    assert_eq!(parse("# Hello, big world\n\n- it's *fine* --- ok").words, 6);
}

#[test]
fn unchanged_blocks_are_found_around_an_edit_even_when_offsets_move() {
    let old = blocks("a\n\nb\n\nc\n\nd");
    let new = blocks("a\n\nb plus\n\nc\n\nd");
    assert_eq!(unchanged(&old, &new), (1, 2));
}

#[test]
fn unchanged_prefix_and_suffix_never_overlap() {
    let old = blocks("a\n\na");
    let new = blocks("a\n\na\n\na");
    assert_eq!(unchanged(&old, &new), (2, 0));
    assert_eq!(unchanged(&new, &old), (2, 0));
}

#[test]
fn block_at_interpolates_and_clamps_in_gaps() {
    let b = blocks("0123456789\n\n\n\nabc");
    assert_eq!(block_at(&b, 5), Some((0, 5.0 / b[0].src.len() as f32)));
    assert_eq!(block_at(&b, 12), Some((0, 1.0)));
    assert_eq!(block_at(&b, 14), Some((1, 0.0)));
    assert_eq!(block_at(&[], 3), None);
}

#[test]
fn copying_across_blocks_and_cells() {
    let b = blocks("one\n\ntwo\n\n- x\n- y\n\n|a|b|\n|-|-|\n|1|2|");
    let end = Pos { block: 4, run: 3, offset: 1 };
    assert_eq!(
        copy_text(&b, Pos { block: 0, run: 0, offset: 1 }, end),
        "ne\n\ntwo\n\nx\ny\n\na\tb\n1\t2"
    );
}

#[test]
fn copying_uses_utf16_offsets_and_skips_image_placeholders() {
    let b = blocks("😀é![p](q)z");
    let p = |offset| Pos { block: 0, run: 0, offset };
    assert_eq!(copy_text(&b, p(2), p(5)), "éz");
}

#[test]
fn split_code_is_copied_back_as_one_listing() {
    let body: Vec<String> = (0..CODE_CHUNK_LINES + 1).map(|i| i.to_string()).collect();
    let b = blocks(&format!("```\n{}\n```", body.join("\n")));
    let to = Pos { block: 1, run: 0, offset: 3 };
    assert_eq!(copy_text(&b, Pos::default(), to), body.join("\n"));
}
