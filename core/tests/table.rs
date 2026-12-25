use mdcore::table::columns;

#[test]
fn tables_that_fit_are_not_stretched() {
    assert_eq!(columns(&[50.0, 100.0], &[20.0, 20.0], 400.0), vec![50.0, 100.0]);
}

#[test]
fn long_columns_give_way_first() {
    // 200 to share: 20 + 30 are needed, and the other 150 follow what each column still wants.
    assert_eq!(columns(&[20.0, 330.0], &[20.0, 30.0], 200.0), vec![20.0, 180.0]);
}

#[test]
fn words_break_only_when_there_is_no_other_way() {
    assert_eq!(columns(&[300.0, 100.0], &[300.0, 100.0], 200.0), vec![150.0, 50.0]);
}

#[test]
fn empty_columns_are_safe() {
    assert_eq!(columns(&[0.0, 0.0], &[0.0, 0.0], 0.0), vec![0.0, 0.0]);
    assert_eq!(columns(&[], &[], 100.0), Vec::<f32>::new());
}

// ---- Changing tables

use mdcore::model::{Align, Kind, parse};
use mdcore::table::{Action, apply, can};

/// Does something to the cell with the caret, `¦`, and shows the caret in the result.
fn act(source: &str, action: Action) -> String {
    let caret = source.find('¦').unwrap();
    let source = source.replace('¦', "");
    let blocks = parse(&source).blocks;
    let place = mdcore::cells::find(&source, &blocks, caret, Default::default()).unwrap();
    let Some(change) = apply(&source, &blocks[place.block], place.row, place.column, caret, action) else {
        return "can't".into();
    };
    let mut out = source.clone();
    out.replace_range(change.range, &change.text);
    out.insert(change.select.start, '¦');
    out
}

const SMALL: &str = "before\n\n|a|b|\n|-|:-:|\n|c¦|dd|\n|e|f|\n\nafter\n";

fn small(table: &str) -> String {
    format!("before\n\n{table}\n\nafter\n")
}

#[test]
fn rows_are_added_moved_and_deleted() {
    let is = |action, rows: &str| {
        assert_eq!(act(SMALL, action), small(&format!("| a   |  b  |\n| --- | :-: |\n{rows}")), "{action:?}");
    };
    is(Action::RowAbove, "| ¦    |     |\n| c   | dd  |\n| e   |  f  |");
    is(Action::RowBelow, "| c   | dd  |\n| ¦    |     |\n| e   |  f  |");
    is(Action::RowDown, "| e   |  f  |\n| c¦   | dd  |");
    is(Action::DeleteRow, "| e¦   |  f  |");
    is(Action::Tidy, "| c¦   | dd  |\n| e   |  f  |");
    assert_eq!(act(SMALL, Action::RowUp), "can't");
}

#[test]
fn columns_are_added_moved_deleted_and_aligned() {
    let is = |action, table: &str| assert_eq!(act(SMALL, action), small(table), "{action:?}");
    is(Action::ColumnBefore, "|     | a   |  b  |\n| --- | --- | :-: |\n| ¦    | c   | dd  |\n|     | e   |  f  |");
    is(Action::ColumnAfter, "| a   |     |  b  |\n| --- | --- | :-: |\n| c   | ¦    | dd  |\n| e   |     |  f  |");
    is(Action::ColumnRight, "|  b  | a   |\n| :-: | --- |\n| dd  | c¦   |\n|  f  | e   |");
    is(Action::DeleteColumn, "|  b  |\n| :-: |\n| dd¦  |\n|  f  |");
    is(Action::Align(Align::Right), "|   a |  b  |\n| --: | :-: |\n|   c¦ | dd  |\n|   e |  f  |");
    is(Action::Align(Align::Left), "| a   |  b  |\n| :-- | :-: |\n| c¦   | dd  |\n| e   |  f  |");
    assert_eq!(act(SMALL, Action::ColumnLeft), "can't");
}

#[test]
fn the_header_stays_at_the_top() {
    let source = "|a¦|\n|-|\n|b|\n";
    for action in [Action::RowAbove, Action::RowUp, Action::RowDown, Action::DeleteRow, Action::DeleteColumn] {
        assert!(!can(2, 1, 0, 0, action));
        assert_eq!(act(source, action), "can't");
    }
    assert_eq!(act(source, Action::RowBelow), "| a   |\n| --- |\n| ¦    |\n| b   |\n");
    // The first row can't take the header's place, and the last can't go further.
    assert!(!can(3, 1, 1, 0, Action::RowUp) && can(3, 1, 2, 0, Action::RowUp) && !can(3, 1, 2, 0, Action::RowDown));
    // Deleting the last row goes back up.
    assert_eq!(act("|a|\n|-|\n|b¦|", Action::DeleteRow), "| a¦   |\n| --- |");
}

#[test]
fn tables_in_quotes_and_lists_keep_their_prefix() {
    let source = "> - | a¦ | b |\n>   |---|---|\n>   | c | d |\n>\n> x\n";
    let expected = "> - | a   | b   |\n>   | --- | --- |\n>   | ¦    |     |\n>   | c   | d   |\n>\n> x\n";
    assert_eq!(act(source, Action::RowBelow), expected);
}

#[test]
fn uneven_rows_lose_nothing() {
    // Cells that are missing are added; cells beyond the header are not shown, but stay.
    let source = "a|b\n-|-\n1¦\n1|2|3|4\n";
    let expected = "| a   | b   |\n| --- | --- |\n| 1¦   |     |\n| 1   | 2   | 3|4 |\n";
    assert_eq!(act(source, Action::Tidy), expected);
}

#[test]
fn line_endings_and_wide_letters_are_kept() {
    let source = "|a|b¦|\r\n|-|-|\r\n|日本語|x\\|y|\r\n";
    let expected = "| a      | b¦    |\r\n| ------ | ---- |\r\n| 日本語 | x\\|y |\r\n";
    assert_eq!(act(source, Action::Tidy), expected);
}

#[test]
fn every_action_does_what_it_says_to_any_table() {
    let parts = ["", "a", "**b**", "x\\|y", "`c`", "é", "long text here", " "];
    let mut seed = 3u32;
    let mut random = |below: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % below
    };
    for _ in 0..3_000 {
        let (rows, columns) = (1 + random(4), 1 + random(4));
        let mut grid: Vec<Vec<&str>> = (0..rows).map(|_| (0..columns).map(|_| parts[random(parts.len())].trim()).collect()).collect();
        let write = |row: &Vec<&str>| format!("|{}|\n", row.join(" | "));
        let mut source = format!("before\n\n{}|{}\n", write(&grid[0]), "---|".repeat(columns));
        source.extend(grid[1..].iter().map(write));
        source += "\nafter\n";
        let blocks = parse(&source).blocks;
        let action = [
            Action::RowAbove, Action::RowBelow, Action::ColumnBefore, Action::ColumnAfter, Action::RowUp, Action::RowDown,
            Action::ColumnLeft, Action::ColumnRight, Action::DeleteRow, Action::DeleteColumn, Action::Align(Align::Center),
            Action::Tidy,
        ][random(12)];
        let (row, column) = (random(rows), random(columns));
        let Some(change) = apply(&source, &blocks[1], row, column, 0, action) else {
            assert!(!can(rows, columns, row, column, action));
            continue;
        };
        assert!(can(rows, columns, row, column, action));
        let mut result = source.clone();
        result.replace_range(change.range, &change.text);
        match action {
            Action::RowAbove => grid.insert(row, vec![""; columns]),
            Action::RowBelow => grid.insert(row + 1, vec![""; columns]),
            Action::ColumnBefore => grid.iter_mut().for_each(|cells| cells.insert(column, "")),
            Action::ColumnAfter => grid.iter_mut().for_each(|cells| cells.insert(column + 1, "")),
            Action::RowUp => grid.swap(row, row - 1),
            Action::RowDown => grid.swap(row, row + 1),
            Action::ColumnLeft => grid.iter_mut().for_each(|cells| cells.swap(column, column - 1)),
            Action::ColumnRight => grid.iter_mut().for_each(|cells| cells.swap(column, column + 1)),
            Action::DeleteRow => {
                grid.remove(row);
            }
            Action::DeleteColumn => grid.iter_mut().for_each(|cells| {
                cells.remove(column);
            }),
            Action::Align(_) | Action::Tidy => {}
        }
        assert!(result.starts_with("before\n\n|") && result.ends_with("|\n\nafter\n"), "{result}");
        let blocks = parse(&result).blocks;
        assert_eq!(blocks.len(), 3, "{result}");
        let Kind::Table { rows, .. } = &blocks[1].kind else { panic!("{result}") };
        let start = blocks[1].src.start;
        let found: Vec<Vec<&str>> = rows
            .iter()
            .map(|row| row.iter().map(|cell| result[start + cell.src.start..start + cell.src.end].trim()).collect())
            .collect();
        assert_eq!(found, grid, "{action:?} {row} {column}\n{source}\n{result}");
    }
}

#[test]
fn a_deleted_table_leaves_no_gap() {
    let gone = |source: &str| {
        let blocks = parse(source).blocks;
        let block = blocks.iter().find(|block| matches!(block.kind, Kind::Table { .. })).unwrap();
        let change = mdcore::table::delete(source, block);
        let mut result = source.to_string();
        result.replace_range(change.range, &change.text);
        result.insert(change.select.start, '¦');
        result
    };
    assert_eq!(gone("a\n\n|b|\n|-|\n|c|\n\nd\n"), "a\n\n¦d\n");
    assert_eq!(gone("a\r\n\r\n|b|\r\n|-|\r\n\r\nd\r\n"), "a\r\n\r\n¦d\r\n");
    assert_eq!(gone("|b|\n|-|"), "¦");
    assert_eq!(gone("a\n\n|b|\n|-|\n"), "a\n\n¦");
    // Text directly above must not join the text below.
    assert_eq!(gone("a\n|b|\n|-|\n|c|\n\nd\n"), "a\n¦\nd\n");
    // The next block directly after it, and tables inside others, whose lines have a prefix.
    assert_eq!(gone("|b|\n|-|\n# d\n"), "¦# d\n");
    assert_eq!(gone("> |b|\n> |-|\n>\n> d\n"), "> ¦\n>\n> d\n");
    assert_eq!(gone("- |b|\n  |-|\n\nd\n"), "- ¦\n\nd\n");
}

#[test]
fn a_copied_table_has_no_prefix() {
    let source = "> - | a | b |\n>   |---|---|\n>   | c | d |\n>\n> x\n";
    let blocks = parse(source).blocks;
    assert_eq!(mdcore::table::markdown(source, &blocks[0]), "| a | b |\n|---|---|\n| c | d |");
}

#[test]
fn spaces_that_markdown_shows_are_kept() {
    let source = "| a¦ | b |\n|---|---|\n| \u{3000}c | \u{a0} |\n";
    let expected = "| a¦   | b   |\n| --- | --- |\n| \u{3000}c | \u{a0}   |\n";
    assert_eq!(act(source, Action::Tidy), expected);
    // Also at the very end of the table.
    let source = "a¦|b\n-|-\nc|d\u{a0}\n\nafter\n";
    let result = act(source, Action::RowBelow);
    assert_eq!(result.matches('\u{a0}').count(), 1);
    assert_eq!(parse(&result.replace('¦', "")).blocks.len(), 2, "{result}");
}
