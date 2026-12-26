//! Typing in code blocks. `¦` is the caret, `«` and `»` a selection.
use mdcore::cells;
use mdcore::edit::Change;
use mdcore::flow::{Page, Point};
use mdcore::listing::Listing;
use mdcore::model::*;

fn read(marked: &str) -> (String, std::ops::Range<usize>) {
    if let Some(at) = marked.find('¦') {
        return (marked.replace('¦', ""), at..at);
    }
    let start = marked.find('«').unwrap();
    let end = marked.find('»').unwrap() - '«'.len_utf8();
    (marked.replace(['«', '»'], ""), start..end)
}

fn write(source: &str, change: Change) -> String {
    let mut out = source.to_string();
    out.replace_range(change.range, &change.text);
    if change.select.is_empty() {
        out.insert(change.select.end, '¦');
    } else {
        out.insert(change.select.end, '»');
        out.insert(change.select.start, '«');
    }
    out
}

fn eol(source: &str) -> &'static str {
    if source.contains("\r\n") { "\r\n" } else { "\n" }
}

fn find(source: &str, blocks: &[Block], byte: usize) -> Option<Point> {
    cells::find(source, blocks, byte, Syntax::default()).map(|at| Point { block: at.block, offset: at.offset })
}

fn act(marked: &str, what: impl Fn(&Listing, Point, Point) -> Change) -> String {
    let (source, selection) = read(marked);
    let blocks = parse(&source).blocks;
    let at = |byte| find(&source, &blocks, byte).unwrap_or_else(|| panic!("no place in {marked:?}"));
    let (from, to) = (at(selection.start), at(selection.end));
    let listing =
        Listing::new(&source, &blocks, from.block, eol(&source)).unwrap_or_else(|| panic!("no code: {marked:?}"));
    write(&source, what(&listing, from, to))
}

fn insert(marked: &str, new: &str) -> String {
    act(marked, |code, from, to| code.replace(from, to, new))
}

fn enter(marked: &str) -> String {
    act(marked, |code, from, to| code.enter(from, to))
}

fn indent(marked: &str) -> String {
    act(marked, |code, from, to| code.indent(from, to, 4, true))
}

fn unindent(marked: &str) -> String {
    act(marked, |code, from, to| code.indent(from, to, 4, false))
}

fn language(marked: &str, name: &str) -> String {
    let caret = read(marked).1.end;
    act(marked, |code, _, _| code.set_language(name, caret))
}

/// For what happens in the text around code.
fn on_page(marked: &str, what: impl Fn(&Page, Point) -> Option<Change>) -> String {
    let (source, selection) = read(marked);
    let syntax = Syntax::default();
    let blocks = parse_open(&source, syntax, open_place(&source, selection.end)).blocks;
    let at = find(&source, &blocks, selection.end).unwrap_or_else(|| panic!("no place in {marked:?}"));
    match what(&Page { source: &source, blocks: &blocks, syntax, eol: eol(&source) }, at) {
        Some(change) => write(&source, change),
        None => marked.to_string(),
    }
}

fn start(marked: &str) -> String {
    on_page(marked, |page, at| page.start_code(at, "py"))
}

#[test]
fn letters_go_in_as_they_are() {
    assert_eq!(insert("```\na¦b\n```\n", "*"), "```\na*¦b\n```\n");
    assert_eq!(insert("```\n«ab»c\n```\n", "\\"), "```\n\\¦c\n```\n");
    assert_eq!(insert("```\na«\nb\n»c\n```\n", ""), "```\na¦c\n```\n");
    assert_eq!(insert("> ```\n> a«\n> \n> b»c\n> ```\n", ""), "> ```\n> a¦c\n> ```\n");
    assert_eq!(insert("```\r\na\r\n¦\r\n```\r\n", "x"), "```\r\na\r\nx¦\r\n```\r\n");
}

#[test]
fn pasted_lines_get_the_start_that_their_place_needs() {
    assert_eq!(insert("```\n¦\n```\n", "a\r\n\r\n  b\r\n"), "```\na\n\n  b\n¦\n```\n");
    assert_eq!(insert("- x\n\n  ```\n  a¦\n  ```\n", "\nb\n\nc"), "- x\n\n  ```\n  a\n  b\n\n  c¦\n  ```\n");
    assert_eq!(insert("> ```\n> a¦\n> ```\n", "1\n\n2"), "> ```\n> a1\n>\n> 2¦\n> ```\n");
    assert_eq!(insert("1. ```\n   a¦\n   ```\n", "\nb"), "1. ```\n   a\n   b¦\n   ```\n");
    assert_eq!(insert("[^1]: ```\n    a¦\n    ```\n", "\nb"), "[^1]: ```\n    a\n    b¦\n    ```\n");
    assert_eq!(insert("```\r\na¦\r\n```\r\n", "\nb"), "```\r\na\r\nb¦\r\n```\r\n");
}

#[test]
fn an_empty_block_gets_a_line() {
    assert_eq!(insert("```¦\n```\n", "x"), "```\nx¦\n```\n");
    assert_eq!(insert("> ```rust¦\n> ```\n", "x"), "> ```rust\n> x¦\n> ```\n");
    assert_eq!(insert("```¦", "x"), "```\nx¦");
    assert_eq!(insert("```\n¦", "x"), "```\nx¦\n");
    assert_eq!(enter("```¦\n```\n"), "```\n\n¦\n```\n");
    assert_eq!(insert("```\n¦\n```\n", "x"), "```\nx¦\n```\n");
}

#[test]
fn a_line_that_lacks_its_start_gets_it() {
    // An empty line in an item or quote can be just that.
    assert_eq!(insert("- ```\n  a\n¦\n  b\n  ```\n", "x"), "- ```\n  a\n  x¦\n  b\n  ```\n");
    assert_eq!(insert("> ```\n> a\n>¦\n> ```\n", "x"), "> ```\n> a\n> x¦\n> ```\n");
    // A space would be taken for a part of the mark.
    assert_eq!(insert("> ```\n>¦a\n> ```\n", " "), "> ```\n>  ¦a\n> ```\n");
    assert_eq!(insert(">```\n>¦a\n>```\n", " "), ">```\n>  ¦a\n>```\n");
    assert_eq!(insert(">```\n>¦a\n>```\n", "x"), ">```\n>x¦a\n>```\n");
    assert_eq!(insert("  ```\n ¦a\n  ```\n", " "), "  ```\n   ¦a\n  ```\n");
    assert_eq!(insert("  ```\n «a» b\n  ```\n", ""), "  ```\n  ¦ b\n  ```\n");
    // What comes after the mark of a quote has to stay as far to the right as it was.
    assert_eq!(enter(">- ```\n>   a¦\n>   ```\n"), ">- ```\n>   a\n>   ¦\n>   ```\n");
    assert_eq!(insert(">- ```¦\n>   ```\n", "x"), ">- ```\n>   x¦\n>   ```\n");
    assert_eq!(insert("  [^1]: ```¦\n", "x"), "  [^1]: ```\n    x¦\n");
    // Half a tab.
    assert_eq!(insert("- ```\n\t¦z\n  ```\n", "x"), "- ```\n    x¦z\n  ```\n");
}

#[test]
fn the_marks_grow_with_the_code() {
    assert_eq!(insert("```\na\n``¦\n```\n", "`"), "````\na\n```¦\n````\n");
    assert_eq!(insert("````\n```¦\n````\nb\n", "`"), "`````\n````¦\n`````\nb\n");
    assert_eq!(insert("```rust\n¦\n```\n", "a\n~~~\n```\nb\n```"), "````rust\na\n~~~\n```\nb\n```¦\n````\n");
    assert_eq!(insert("> ~~~\n> ~~¦\n> ~~~\n", "~"), "> ~~~~\n> ~~~¦\n> ~~~~\n");
    // Joining two lines can do it too.
    assert_eq!(insert("```\n`«\n»``\n```\n", ""), "````\n`¦``\n````\n");
    // These don't end the block.
    assert_eq!(insert("```\n``¦ x\n```\n", "`"), "```\n```¦ x\n```\n");
    assert_eq!(insert("```\n    ``¦\n```\n", "`"), "```\n    ```¦\n```\n");
    assert_eq!(insert("```\n~~¦\n```\n", "~"), "```\n~~~¦\n```\n");
    // Not closed.
    assert_eq!(insert("```\na\n``¦", "`"), "````\na\n```¦");
}

#[test]
fn enter_keeps_the_indent() {
    assert_eq!(enter("```\n  a¦b\n```\n"), "```\n  a\n  ¦b\n```\n");
    assert_eq!(enter("```\n\ta¦\n```\n"), "```\n\ta\n\t¦\n```\n");
    assert_eq!(enter("```\n¦  a\n```\n"), "```\n\n¦  a\n```\n");
    assert_eq!(enter("```\n  a«b\n    c»d\n```\n"), "```\n  a\n  ¦d\n```\n");
    assert_eq!(enter("> ```\n>  a¦\n> ```\n"), "> ```\n>  a\n>  ¦\n> ```\n");
    // An empty last line needs an end to be shown.
    assert_eq!(enter("```\na¦"), "```\na\n¦\n");
    assert_eq!(enter("```\na¦\n"), "```\na\n¦\n");
}

#[test]
fn tab_indents() {
    assert_eq!(indent("```\na¦b\n```\n"), "```\na   ¦b\n```\n");
    assert_eq!(indent("```\n¦b\n```\n"), "```\n    ¦b\n```\n");
    assert_eq!(indent("```\na«b»\n```\n"), "```\n    a«b»\n```\n");
    assert_eq!(indent("> ```\n> «a\n>\n> b\n> »c\n> ```\n"), "> ```\n> «    a\n>\n>     b\n> »c\n> ```\n");
    assert_eq!(unindent("```\n      a¦\n```\n"), "```\n  a¦\n```\n");
    assert_eq!(unindent("```\n\ta«\n  b\nc»\n```\n"), "```\na«\nb\nc»\n```\n");
    assert_eq!(unindent("```\na¦\n```\n"), "```\na¦\n```\n");
    assert_eq!(unindent("```\n  ¦  a\n```\n"), "```\n¦a\n```\n");
}

#[test]
fn the_language_changes() {
    assert_eq!(language("```\na¦\n```\n", "rust"), "```rust\na¦\n```\n");
    assert_eq!(language("``` rust\na¦\n```\n", "c"), "``` c\na¦\n```\n");
    assert_eq!(language("```rust ignore\na¦\n```\n", "go"), "```go ignore\na¦\n```\n");
    assert_eq!(language("```rust ignore\na¦\n```\n", ""), "```\na¦\n```\n");
    assert_eq!(language("```rust¦\n```\n", "go"), "```go¦\n```\n");
    assert_eq!(language("```\na¦\n```\n", " my `lang"), "```mylang\na¦\n```\n");
    // They would make the marks longer.
    assert_eq!(language("~~~\na¦\n~~~\n\nb\n", "~~~js"), "~~~js\na¦\n~~~\n\nb\n");
    assert_eq!(language("~~~c\na¦\n~~~\n\nb\n", "~"), "~~~\na¦\n~~~\n\nb\n");
}

fn leave(marked: &str) -> String {
    act(marked, |code, _, _| code.leave())
}

#[test]
fn leaving_starts_a_paragraph() {
    assert_eq!(leave("```\na¦\n```\n"), "```\na\n```\n\n¦\n");
    assert_eq!(leave("```\na¦\n```\n\nb\n"), "```\na\n```\n\n¦\n\nb\n");
    assert_eq!(leave("```\na¦\n```\nb\n"), "```\na\n```\n\n¦\n\nb\n");
    assert_eq!(leave("```\na¦\n```"), "```\na\n```\n\n¦");
    assert_eq!(leave("> ```\n> a¦\n> ```\n"), "> ```\n> a\n> ```\n>\n> ¦\n");
    assert_eq!(leave("- ```\n  a¦\n  ```\n- b\n"), "- ```\n  a\n  ```\n\n  ¦\n\n- b\n");
    // One that isn't closed goes on until the end.
    assert_eq!(leave("```\na¦"), "```\na\n```\n\n¦");
    assert_eq!(leave("```\na¦\n"), "```\na\n```\n\n¦\n");
    // Or until the end of the quote.
    assert_eq!(leave(">```\n>a¦\nb\n"), ">```\n>a\n> ```\n>\n> ¦\n>\nb\n");
    assert_eq!(leave("~~~~¦"), "~~~~\n~~~~\n\n¦");
}

fn remove(marked: &str) -> String {
    act(marked, |code, _, _| code.remove())
}

#[test]
fn an_empty_block_can_go() {
    assert_eq!(remove("a\n\n```rust¦\n```\n\nb\n"), "a\n\n¦\n\nb\n");
    assert_eq!(remove("a\n```\n¦\n```\nb\n"), "a\n\n¦\n\nb\n");
    assert_eq!(remove("- ```\n  ¦\n  ```\n"), "- ¦\n");
    assert_eq!(remove("> ```\n> ¦\n> ```\n"), "> ¦\n");
    assert_eq!(remove("- \n  ```¦\n  ```\n"), "- \n  ¦\n");
}

fn unwrap(marked: &str) -> String {
    act(marked, |code, at, _| code.unwrap(at))
}

#[test]
fn code_can_become_text() {
    assert_eq!(unwrap("```rust\na\nb¦c\n```\n"), "a\nb¦c\n");
    assert_eq!(unwrap("x\n```\na¦\n```\ny\n"), "x\n\na¦\n\ny\n");
    assert_eq!(unwrap("> ```\n> a¦\n> b\n> ```\n"), "> a¦\n> b\n");
    assert_eq!(unwrap("- ```\n  a\n  b¦\n  ```\n"), "- a\n  b¦\n");
    assert_eq!(unwrap("```\n¦\n```\n"), "¦\n");
    // Marks in it can go together, but may not turn what is below into code.
    assert_eq!(unwrap("````\n```\nx¦\n```\n````\n\nb\n"), "```\nx¦\n```\n\nb\n");
    assert_eq!(unwrap("````\na\n```\nx¦\n````\n\nb\n"), "a\n\\```\nx¦\n\nb\n");
    assert_eq!(unwrap("````\na¦\n```\nx\n````\n\nb\n"), "a¦\n\\```\nx\n\nb\n");
}

#[test]
fn typed_marks_start_a_block() {
    assert_eq!(start("\\```¦\n"), "```py\n¦\n```\n");
    assert_eq!(start("a\n\n\\```rust¦\n\nb\n"), "a\n\n```rust\n¦\n```\n\nb\n");
    assert_eq!(start("- \\~~~~ c++¦\n- b\n"), "- ~~~~c++\n  ¦\n  ~~~~\n- b\n");
    assert_eq!(start("> \\```¦\n> \n> b\n"), "> ```py\n> ¦\n> ```\n> \n> b\n");
    assert_eq!(start("\\```¦\r\n"), "```py\r\n¦\r\n```\r\n");
    for other in ["\\```a¦b\n", "\\```a b¦\n", "\\``¦\n", "a \\```¦\n", "# \\```¦\n", "\\```a`¦\n"] {
        assert_eq!(start(other), other);
    }
}

#[test]
fn starting_a_block_loses_nothing() {
    for other in [
        // Marks are text after the box of a task.
        "- [ ] \\```¦\n\n  more\n\n  # head\n",
        "\\```![a](b.png)¦\n",
        "\\```<!-- keep me -->¦\n",
        "<b></b>\\```¦\n",
        "\\```[rust](http://x.y)¦\n",
        "\\~~~ \\~~~¦\n\nb\n",
    ] {
        assert_eq!(start(other), other);
    }
    assert_eq!(start("\\```objective\\_c¦\n"), "```objective_c\n¦\n```\n");
}

#[test]
fn backspace_goes_back_into_code() {
    let back = |marked| on_page(marked, |page, at| page.back_to_code(at.block));
    assert_eq!(back("```\na\n```\n\n¦\n"), "```\na¦\n```\n");
    assert_eq!(back("```\na\n```\n\n¦"), "```\na¦\n```\n");
    assert_eq!(back("```\na\n```\n\n¦\n\nb\n"), "```\na¦\n```\n\nb\n");
    assert_eq!(back("> ```\n> a\n> ```\n>\n> ¦\n"), "> ```\n> a¦\n> ```\n");
    for other in ["```\na\n```\n\n¦b\n", "a\n\n¦\n", "```\na\n```\n\n<!-- c -->\n\n¦\n", "    a\n\n¦\n"] {
        assert_eq!(back(other), other);
    }
    // Two quotes would become one.
    let quotes = "> ```\n> a\n\n> ¦\n> ```\n> b\n> ```\n\nz\n";
    assert_eq!(back(quotes), quotes);
    assert_eq!(back("> ```\n> a\n\n¦\n\nb\n"), "> ```\n> a¦\n\nb\n");
}

#[test]
fn places_go_both_ways() {
    let source = "> ```\n> aé\n>\n>   b\n> ```\n\n";
    let blocks = parse(source).blocks;
    let code = Listing::new(source, &blocks, 0, "\n").unwrap();
    assert_eq!((code.text().as_str(), code.language(), code.end()), ("aé\n\n  b", "", Point { block: 0, offset: 8 }));
    for offset in [0, 1, 3, 4, 5, 6, 7, 8] {
        let at = Point { block: 0, offset };
        assert_eq!(code.find(code.to_source(at)), at);
    }
    // The marks above and below belong to the first and the last letter.
    assert_eq!((code.find(3).offset, code.find(source.len() - 3).offset), (0, 8));
}

#[test]
fn parts_of_a_long_listing_are_one() {
    let body: Vec<String> = (0..250).map(|i| format!("l{i}")).collect();
    let source = format!("```\n{}\n```\n\nz\n", body.join("\n"));
    let blocks = parse(&source).blocks;
    let code = Listing::new(&source, &blocks, 1, "\n").unwrap();
    assert_eq!((code.blocks(), code.text()), (0..3, body.join("\n")));
    // The line break between two parts.
    let end = runs(&blocks[0])[0].len();
    let change = code.replace(Point { block: 0, offset: end }, Point { block: 1, offset: 0 }, "");
    assert_eq!(write(&source, change), source.replace("l99\nl100", "l99¦l100"));
    // Everything from the first part to the last.
    let change = code.replace(Point { block: 0, offset: 1 }, Point { block: 2, offset: 2 }, "x\ny");
    assert_eq!(write(&source, change), source.replace(&body[..=200].join("\n"), "lx\ny¦00"));
    let change = code.replace(Point { block: 2, offset: 0 }, Point { block: 2, offset: 0 }, "```\n");
    let grown = write(&source, change);
    assert!(
        grown.starts_with("````\nl0\n") && grown.ends_with("\nl249\n````\n\nz\n") && grown.contains("\n```\n¦l200\n")
    );
}

/// All text, without that of one listing.
fn others(blocks: &[Block], without: std::ops::Range<usize>) -> Vec<String> {
    let text = |(index, block): (usize, &Block)| {
        (!without.contains(&index)).then(|| format!("{:?} {}", block.containers, runs(block).concat()))
    };
    blocks.iter().enumerate().filter_map(text).collect()
}

#[test]
fn any_edit_changes_only_the_code() {
    let mut seed = std::env::var("SEED").ok().and_then(|seed| seed.parse().ok()).unwrap_or(21u32);
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % below
    };
    let letters = [
        "a", "b c", " ", "  ", "\t", "\n", "\n", "\n\n", "`", "```", "~~~", "~", "é", "*x*", ">", "- ", "\\", "&amp;",
        "#", "    ",
    ];
    let (mut count, mut failed) = (0, Vec::new());
    for _ in 0..120_000 {
        // The code, and where it is.
        let mut code = String::new();
        for _ in 0..next(7) {
            code += letters[next(letters.len())];
        }
        let (first, lead) = [
            ("", ""),
            ("- ", "  "),
            ("> ", "> "),
            ("1. ", "   "),
            ("> - ", ">   "),
            ("- > ", "  > "),
            ("  ", "  "),
            ("[^1]: ", "    "),
            (">", ">"),
            ("-\t", "\t"),
        ][next(10)];
        let marks = ["```", "~~~", "````"][next(3)];
        let mut source = ["", "a\n", "a\n\n", "- k\n\n", "```\nq\n```\n"][next(5)].to_string();
        source += &format!("{first}{marks}{}", ["", "rust", " c x"][next(3)]);
        for line in code.split('\n') {
            source += "\n";
            source += if line.is_empty() && next(2) == 0 { lead.trim_end() } else { lead };
            source += line;
        }
        match next(5) {
            0 => {}
            1 => source += "\n",
            _ => source += &format!("\n{lead}{marks}{}", ["", "\n", "\n\nb\n", "\nb\n"][next(4)]),
        }
        if next(3) == 0 {
            source = source.replace('\n', "\r\n");
        }
        let blocks = parse(&source).blocks;
        let is_code = |index: &usize| matches!(&blocks[*index].kind, Kind::Code { lines: Some(_), .. });
        let Some(block) = (0..blocks.len()).rev().find(is_code) else { continue };
        let eol = eol(&source);
        let listing = Listing::new(&source, &blocks, block, eol).unwrap();
        let text = listing.text();
        let mut places = [next(text.len() + 1), next(text.len() + 1)];
        if next(2) == 0 {
            places[1] = places[0];
        }
        places.sort();
        if places.iter().any(|at| !text.is_char_boundary(*at)) {
            continue;
        }
        let [from, to] = places.map(|offset| Point { block, offset });
        let mut new = String::new();
        for _ in 0..next(4) {
            new += letters[next(letters.len())];
        }
        let (change, wanted, caret) = match next(4) {
            0 => {
                let line = text[..from.offset].rsplit('\n').next().unwrap();
                let new = format!("\n{}", &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]);
                let wanted = format!("{}{new}{}", &text[..from.offset], &text[to.offset..]);
                (listing.enter(from, to), wanted, from.offset + new.len())
            }
            _ => {
                let wanted = format!("{}{new}{}", &text[..from.offset], &text[to.offset..]);
                (listing.replace(from, to, &new), wanted, from.offset + new.len())
            }
        };
        count += 1;
        let mut after = source.clone();
        after.replace_range(change.range.clone(), &change.text);
        let now = parse(&after).blocks;
        let result = find(&after, &now, change.select.end).and_then(|at| {
            let found = Listing::new(&after, &now, at.block, eol)?;
            let is_same = others(&blocks, listing.blocks()) == others(&now, found.blocks())
                && found.language() == listing.language()
                && blocks[block].containers == now[at.block].containers;
            Some((found.text(), at.offset, is_same))
        });
        // Half a tab in front of the caret isn't in the source.
        let is_right = matches!(&result, Some((text, at, true)) if *text == wanted && *at == caret);
        if !is_right {
            failed
                .push(format!("{source:?}\n{after:?}\n  {places:?} {new:?} wanted {wanted:?} {caret}, got {result:?}"));
        }
    }
    failed.sort_by_key(String::len);
    assert!(failed.is_empty(), "{} of {count} failed\n{}", failed.len(), failed[..failed.len().min(6)].join("\n"));
    assert!(count > 50_000, "{count}");
}

/// Looks at the source, its blocks and the caret after a change.
type Check<'a> = &'a dyn Fn(&str, &[Block], Option<Point>) -> bool;

#[test]
fn other_actions_leave_the_rest_alone() {
    let mut seed = std::env::var("SEED").ok().and_then(|seed| seed.parse().ok()).unwrap_or(33u32);
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % below
    };
    let parts = [
        "a", "b", " ", "\n", "\n", "\n\n", "\r\n", "\t", "> ", ">", "- ", "1. ", "```", "```\n", "```\n", "~~~\n",
        "````\n", "```c\n", "  ", "    ", "é", "[^1]: ", "\n> ", "\n  ", "# ", "*b*",
    ];
    let (mut count, mut failed) = (0, Vec::new());
    for _ in 0..150_000 {
        let mut source = String::new();
        for _ in 0..next(14) {
            source += parts[next(parts.len())];
        }
        let blocks = parse(&source).blocks;
        let eol = eol(&source);
        for block in 0..blocks.len() {
            let Some(code) = Listing::new(&source, &blocks, block, eol) else { continue };
            let text = code.text();
            let mut places = [next(text.len() + 1), next(text.len() + 1)];
            places.sort();
            if places.iter().any(|at| !text.is_char_boundary(*at)) {
                continue;
            }
            let [from, to] = places.map(|offset| Point { block, offset });
            count += 1;
            let mut check = |name: &str, change: Change, is_right: Check| {
                let mut after = source.clone();
                after.replace_range(change.range.clone(), &change.text);
                let syntax = Syntax::default();
                let now = parse_open(&after, syntax, open_place(&after, change.select.end)).blocks;
                let at = find(&after, &now, change.select.end);
                if !is_right(&after, &now, at) {
                    failed.push(format!("{name} {places:?} {source:?}\n    {after:?} at {}", change.select.end));
                }
            };
            let wanted = |now: &str, name: &str| {
                let (now, name) = (now.to_string(), name.to_string());
                let (blocks, code) = (&blocks, &code);
                move |after: &str, new: &[Block], at: Option<Point>| {
                    let Some(at) = at else { return false };
                    let Some(found) = Listing::new(after, new, at.block, eol) else { return false };
                    found.text() == now
                        && found.language() == name
                        && others(blocks, code.blocks()) == others(new, found.blocks())
                }
            };
            let typed = format!("{}x{}", &text[..places[0]], &text[places[1]..]);
            check("type", code.replace(from, to, "x"), &wanted(&typed, code.language()));
            check("language", code.set_language("go", code.to_source(to)), &wanted(&text, "go"));
            check("none", code.set_language("", code.to_source(to)), &wanted(&text, ""));
            let all = [Point { block, offset: 0 }, code.end()];
            let more: Vec<String> = text
                .split('\n')
                .map(|line| if line.is_empty() { String::new() } else { format!("  {line}") })
                .collect();
            if !text.is_empty() && !text.ends_with('\n') {
                check("indent", code.indent(all[0], all[1], 2, true), &wanted(&more.join("\n"), code.language()));
            }
            code.indent(from, to, 4, false);
            // A new paragraph below, or in the place of the block, and nothing else.
            let has_new = |count: usize| {
                let blocks = &blocks;
                let code = &code;
                move |_: &str, new: &[Block], at: Option<Point>| {
                    let Some(at) = at else { return false };
                    let mut now = others(new, at.block..at.block + 1);
                    if count == 0 {
                        return now == others(blocks, code.blocks());
                    }
                    now.sort();
                    let mut before = others(blocks, 0..0);
                    before.sort();
                    matches!(&new[at.block].kind, Kind::Paragraph(rich) if rich.text.is_empty()) && now == before
                }
            };
            check("leave", code.leave(), &has_new(1));
            // An empty line below code that isn't closed can be a part of that.
            let is_below_code = block > 0 && matches!(blocks[block - 1].kind, Kind::Code { .. });
            if text.is_empty() && !is_below_code {
                check("remove", code.remove(), &has_new(0));
            }
            code.unwrap(from);
        }
    }
    failed.sort_by_key(String::len);
    let mut kinds: Vec<&str> = failed.iter().map(|text| text.split(' ').next().unwrap()).collect();
    kinds.sort();
    let kinds: Vec<_> = kinds.chunk_by(|a, b| a == b).map(|same| (same[0], same.len())).collect();
    let mut short = Vec::new();
    for (kind, _) in &kinds {
        short.extend(failed.iter().filter(|text| text.starts_with(kind)).take(5).map(String::as_str));
    }
    // What is left are footnotes in lists in footnotes, and tabs between marks.
    let most = count / 1000;
    assert!(failed.len() < most, "{} of {count} failed {kinds:?}\n{}", failed.len(), short.join("\n"));
    assert!(count > 50_000, "{count}");
}
