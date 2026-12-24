use mdcore::insert::*;
use std::path::Path;

fn link(range: std::ops::Range<usize>, label: &str, address: &str, rest: &str) -> Option<Link> {
    Some(Link { range, label: label.into(), address: address.into(), rest: rest.into() })
}

#[test]
fn heading_level_of_a_line() {
    assert_eq!(heading_level("## Title"), 2);
    assert_eq!(heading_level("###### a"), 6);
    assert_eq!(heading_level("#tag"), 0);
    assert_eq!(heading_level("####### a"), 0);
    assert_eq!(heading_level("text"), 0);
    assert_eq!(heading_level(""), 0);
}

#[test]
fn writes_links_that_parse_back() {
    assert_eq!(write_link("site", "https://a.b/c", ""), "[site](https://a.b/c)");
    // Without a text, the address is shown.
    assert_eq!(write_link("", "https://a.b", ""), "[https://a.b](https://a.b)");
    assert_eq!(write_link("a [b] \\", "x.md", ""), "[a \\[b\\] \\\\](x.md)");
    assert_eq!(write_link("a", "my notes.md", ""), "[a](<my notes.md>)");
    assert_eq!(write_link("a", "x_(y)", ""), "[a](<x_(y)>)");
    assert_eq!(write_link("a", "x<y> z", ""), "[a](<x%3Cy%3E z>)");
    assert_eq!(write_link("a", " www.a.b ", ""), "[a](https://www.a.b)");
    assert_eq!(write_link("a", "x.md", "\"title\""), "[a](x.md \"title\")");
    // A line break would end the paragraph or the link.
    assert_eq!(write_link("a\r\nb", "x\ny", ""), "[a b](<x y>)");
}

#[test]
fn finds_the_link_at_the_caret() {
    assert_eq!(link_at("see [a](b) end", 5..5), link(4..10, "a", "b", ""));
    assert_eq!(link_at("see [a](b) end", 4..10), link(4..10, "a", "b", ""));
    assert_eq!(link_at("[a](<b c> \"t\")", 2..2), link(0..14, "a", "b c", "\"t\""));
    assert_eq!(link_at("[x \\[y\\]](z(1))", 3..3), link(0..15, "x [y]", "z(1)", ""));
    assert_eq!(link_at("é [a](b)", 5..5), link(3..9, "a", "b", ""));
    assert_eq!(link_at("[a](b) [c](d)", 9..9), link(7..13, "c", "d", ""));
    assert_eq!(link_at("see [a](b) end", 1..1), None);
    assert_eq!(link_at("see [a](b) end", 1..6), None);
    assert_eq!(link_at("![a](b)", 3..3), None);
    assert_eq!(link_at("[a] (b) [c", 1..1), None);
}

#[test]
fn a_link_round_trips() {
    for (label, address) in [("a [b] \\ c", "x y(z).md"), ("é", "https://a.b/?q=1#z"), ("*b*", "a%20b.md")] {
        let text = write_link(label, address, "");
        assert_eq!(link_at(&text, 1..1), link(0..text.len(), label, address, ""), "{text}");
    }
}

#[test]
fn long_lines_of_brackets_are_quick() {
    let line = "[a](".repeat(50_000);
    let start = std::time::Instant::now();
    assert_eq!(link_at(&line, 100_000..100_000), None);
    assert!(start.elapsed().as_secs_f32() < 1.0, "{:?}", start.elapsed());
}

#[test]
fn addresses_of_pictures_inside_the_folder() {
    let inside = |file: &str| address_within(Path::new(r"C:\Docs\Notes"), Path::new(file));
    assert_eq!(inside(r"C:\Docs\Notes\a.png").as_deref(), Some("a.png"));
    assert_eq!(inside(r"C:\Docs\Notes\img\b (1).png").as_deref(), Some("img/b%20%281%29.png"));
    assert_eq!(inside(r"C:\Docs\Notes\50%#1?.png").as_deref(), Some("50%25%231%3F.png"));
    assert_eq!(inside(r"C:\Docs\Notes\é日.png").as_deref(), Some("é日.png"));
    // Windows ignores case in paths.
    assert_eq!(inside(r"c:\docs\NOTES\A.png").as_deref(), Some("A.png"));
    assert_eq!(inside(r"C:\Docs\Notes2\a.png"), None);
    assert_eq!(inside(r"C:\Docs\a.png"), None);
    assert_eq!(inside(r"D:\Docs\Notes\a.png"), None);
    assert_eq!(inside(r"C:\Docs\Notes\..\a.png"), None);
}

#[test]
fn picture_addresses_lead_back_to_the_file() {
    let base = Path::new(r"C:\n");
    for name in ["a b.png", "50%.png", "a#b?.png", "x(1)[2]<3>.png", "é&_*.png"] {
        let address = address_within(base, &base.join("images").join(name)).unwrap();
        let found = mdcore::links::image_path(Some(base), &address).unwrap();
        assert_eq!(found, base.join("images/").join(name), "{address}");
        let doc = mdcore::model::parse(&write_image(name, &address));
        let mdcore::model::Kind::Paragraph(text) = &doc.blocks[0].kind else { panic!("{address}") };
        assert_eq!(text.images[0].src, address);
    }
}

#[test]
fn picture_text_comes_from_the_file_name() {
    assert_eq!(write_image("team [2026].final.png", "x.png"), "![team \\[2026\\].final](x.png)");
}

#[test]
fn picks_a_name_that_is_free() {
    let taken = ["a.png", "a-2.png", "b"];
    let free = |name: &str| free_name(name, |name| taken.contains(&name));
    assert_eq!(free("c.png"), "c.png");
    assert_eq!(free("a.png"), "a-3.png");
    assert_eq!(free("b"), "b-2");
}

#[test]
fn recognises_pictures() {
    assert!(is_picture(Path::new("a.PNG")));
    assert!(is_picture(Path::new("a.b.jpeg")));
    assert!(!is_picture(Path::new("png")));
    assert!(!is_picture(Path::new("a.md")));
}
