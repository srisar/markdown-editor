//! Tables: how wide the preview draws their columns, and changing their rows and columns.
use crate::edit::Change;
use crate::model::{Align, Block, Kind};

/// Shares `available` between columns. `natural` is each column's width without
/// wrapping and `min` the width of its longest word.
pub fn columns(natural: &[f32], min: &[f32], available: f32) -> Vec<f32> {
    let wanted: f32 = natural.iter().sum();
    let needed: f32 = min.iter().sum();
    if wanted <= available {
        return natural.to_vec();
    }
    if needed >= available {
        return min.iter().map(|min| min * available / needed).collect();
    }
    let share = (available - needed) / (wanted - needed);
    natural.iter().zip(min).map(|(natural, min)| min + (natural - min) * share).collect()
}

/// What markdown leaves out around text. Other spaces, such as `\u{a0}`, are text.
const BLANK: [char; 4] = [' ', '\t', '\r', '\n'];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    RowAbove,
    RowBelow,
    ColumnBefore,
    ColumnAfter,
    RowUp,
    RowDown,
    ColumnLeft,
    ColumnRight,
    DeleteRow,
    DeleteColumn,
    Align(Align),
    /// Only lines up the markdown, and adds cells that are missing.
    Tidy,
}

/// Whether an action makes sense for a cell. The first row is the header, which can't move.
pub fn can(rows: usize, columns: usize, row: usize, column: usize, action: Action) -> bool {
    match action {
        Action::RowAbove | Action::DeleteRow => row > 0,
        Action::RowUp => row > 1,
        Action::RowDown => row > 0 && row + 1 < rows,
        Action::ColumnLeft => column > 0,
        Action::ColumnRight => column + 1 < columns,
        Action::DeleteColumn => columns > 1,
        _ => true,
    }
}

struct Row {
    /// The markdown of each cell, without the spaces around it.
    cells: Vec<String>,
    /// Anything after the last column. Markdown doesn't show it, but it is not ours to remove.
    rest: String,
}

/// Does something to a table, given one of its cells, and writes it again with its columns lined
/// up. The caret stays with its text, or goes to the cell that was added.
pub fn apply(source: &str, block: &Block, row: usize, column: usize, caret: usize, action: Action) -> Option<Change> {
    let Kind::Table { align, rows } = &block.kind else { return None };
    let columns = align.len();
    if row >= rows.len() || column >= columns || !can(rows.len(), columns, row, column, action) {
        return None;
    }
    let start = block.src.start;
    let written = source.get(block.src.clone())?.trim_end_matches(BLANK);
    let first_line = written.lines().next()?;
    let eol = if written[first_line.len()..].starts_with("\r\n") { "\r\n" } else { "\n" };
    let second_line = written.lines().nth(1)?;
    // In a quote or a list, lines start with something that isn't part of the table.
    let bare = second_line.trim_start_matches([' ', '\t', '>']);
    let prefix = &second_line[..second_line.len() - bare.len()];
    let mut sides: Vec<(bool, bool)> = bare
        .trim_matches(['|', ' ', '\t'])
        .split('|')
        .map(|side| (side.trim().starts_with(':'), side.trim().ends_with(':')))
        .collect();
    sides.resize(columns, (false, false));

    // How far the caret is into the text of its cell.
    let mut inside = 0;
    let mut grid = Vec::with_capacity(rows.len() + 1);
    for (index, cells) in rows.iter().enumerate() {
        let read = |src: &std::ops::Range<usize>| source.get(start + src.start..start + src.end).unwrap_or_default();
        let mut texts: Vec<String> = cells.iter().map(|cell| read(&cell.src).trim_matches(BLANK).to_string()).collect();
        texts.resize(columns, String::new());
        if index == row
            && let Some(cell) = cells.get(column)
        {
            let text = read(&cell.src);
            let begin = start + cell.src.start + text.len() - text.trim_start_matches(BLANK).len();
            inside = caret.saturating_sub(begin).min(texts[column].len());
        }
        let end = start + cells.last().map_or(0, |cell| cell.src.end);
        let line = source[end..].lines().next().unwrap_or_default().trim_matches(BLANK);
        let line = line.strip_prefix('|').unwrap_or(line).trim_matches(BLANK);
        let rest = line.strip_suffix('|').filter(|rest| !rest.ends_with('\\')).unwrap_or(line).trim_matches(BLANK);
        grid.push(Row { cells: texts, rest: rest.to_string() });
    }

    let (mut row, mut column) = (row, column);
    let empty = || Row { cells: vec![String::new(); columns], rest: String::new() };
    match action {
        Action::RowAbove | Action::RowBelow => {
            row += (action == Action::RowBelow) as usize;
            grid.insert(row, empty());
        }
        Action::ColumnBefore | Action::ColumnAfter => {
            column += (action == Action::ColumnAfter) as usize;
            grid.iter_mut().for_each(|row| row.cells.insert(column, String::new()));
            sides.insert(column, (false, false));
        }
        Action::RowUp | Action::RowDown => {
            let to = if action == Action::RowUp { row - 1 } else { row + 1 };
            grid.swap(row, to);
            row = to;
        }
        Action::ColumnLeft | Action::ColumnRight => {
            let to = if action == Action::ColumnLeft { column - 1 } else { column + 1 };
            grid.iter_mut().for_each(|row| row.cells.swap(column, to));
            sides.swap(column, to);
            column = to;
        }
        Action::DeleteRow => {
            grid.remove(row);
            row = row.min(grid.len() - 1);
        }
        Action::DeleteColumn => {
            grid.iter_mut().for_each(|row| drop(row.cells.remove(column)));
            sides.remove(column);
            column = column.min(sides.len() - 1);
        }
        Action::Align(align) => {
            sides[column] = match align {
                Align::Left => (true, false),
                Align::Center => (true, true),
                Align::Right => (false, true),
            };
        }
        Action::Tidy => {}
    }
    match action {
        Action::RowAbove | Action::RowBelow | Action::ColumnBefore | Action::ColumnAfter => inside = 0,
        Action::DeleteRow | Action::DeleteColumn => inside = grid[row].cells[column].len(),
        _ => {}
    }

    let widths: Vec<usize> = (0..sides.len())
        .map(|column| grid.iter().map(|row| width(&row.cells[column])).max().unwrap_or(0).clamp(3, WIDEST))
        .collect();
    let mut text = String::new();
    let mut select = start;
    for (index, line) in grid.iter().enumerate() {
        if index > 0 {
            text += eol;
            text += prefix;
        }
        for (at, cell) in line.cells.iter().enumerate() {
            let room = widths[at].saturating_sub(width(cell));
            let before = match sides[at] {
                _ if cell.is_empty() => 0,
                (true, true) => room / 2,
                (false, true) => room,
                _ => 0,
            };
            text += "| ";
            text.extend(std::iter::repeat_n(' ', before));
            if (index, at) == (row, column) {
                select = start + text.len() + inside.min(cell.len());
            }
            text += cell;
            text.extend(std::iter::repeat_n(' ', room - before + 1));
        }
        text.push('|');
        if !line.rest.is_empty() {
            text += &format!(" {} |", line.rest);
        }
        if index == 0 {
            text += eol;
            text += prefix;
            for (side, width) in sides.iter().zip(&widths) {
                let (left, right) = (if side.0 { ":" } else { "-" }, if side.1 { ":" } else { "-" });
                text += &format!("| {left}{}{right} ", "-".repeat(width - 2));
            }
            text.push('|');
        }
    }
    Some(Change { range: start..start + written.len(), text, select: select..select })
}

/// Deletes a whole table, and the empty line after it.
pub fn delete(source: &str, block: &Block) -> Change {
    let start = block.src.start;
    let mut end = start + source[block.src.clone()].trim_end_matches(BLANK).len();
    // In a quote or a list, the line starts with something that stays.
    if source[..start].is_empty() || source[..start].ends_with('\n') {
        let after = |at: usize| source[at..].find('\n').map_or(source.len(), |found| at + found + 1);
        end = after(end);
        // That line has to stay if nothing else keeps the text above and below apart.
        let is_apart = source[..start].lines().last().is_none_or(|line| line.trim().is_empty());
        if is_apart && source[end..after(end)].trim().is_empty() {
            end = after(end);
        }
    }
    Change { range: start..end, text: String::new(), select: start..start }
}

/// The markdown of a table, without what a quote or a list puts in front of its lines.
pub fn markdown(source: &str, block: &Block) -> String {
    let lines = source[block.src.clone()].trim_end_matches(BLANK).lines();
    lines.map(|line| line.trim_start_matches([' ', '\t', '>'])).collect::<Vec<_>>().join("\n")
}

/// Longer cells than this don't make the whole column wider.
const WIDEST: usize = 80;

/// How many columns text takes in a font where all letters are as wide.
fn width(text: &str) -> usize {
    text.chars()
        .map(|c| match c as u32 {
            0x300..=0x36F | 0x200B..=0x200F | 0xFE00..=0xFE0F => 0,
            0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE6F
            | 0xFF00..=0xFF60 | 0x1F300..=0x1FAFF => 2,
            _ => 1,
        })
        .sum()
}
