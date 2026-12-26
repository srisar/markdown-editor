//! The cells of a table, and what fits in them.
use crate::listing;
use crate::model::{Block, Kind, Syntax, block_at};
use crate::typing::Target;

/// A place in the preview: in a cell, or in other text, which has only row and column 0. `offset`
/// is in bytes of the text there; what is beyond its end are spaces, which markdown leaves out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub block: usize,
    pub row: usize,
    pub column: usize,
    pub offset: usize,
}

/// Finds the text or cell that holds a byte of the source.
pub fn find(source: &str, blocks: &[Block], byte: usize, syntax: Syntax) -> Option<Place> {
    let (mut block, _) = block_at(blocks, byte)?;
    if let Some(at) = listing::find(source, blocks, block, byte) {
        return Some(Place { block: at.block, row: 0, column: 0, offset: at.offset });
    }
    // Marks at the start of a line are before the block that they are for.
    if byte >= blocks[block].src.end || blocks[block].src.start > byte || !is_text(&blocks[block]) {
        let next = blocks.get(block + 1).filter(|next| {
            let between = source.get(byte..next.src.start);
            is_text(next) && between.is_some_and(|marks| !marks.contains(['\n', '\r']))
        });
        // A heading goes on to the start of the next line.
        let previous = blocks[block].src.end == byte && !source[..byte].ends_with(['\n', '\r']);
        block += (next.is_some() && !(previous && is_text(&blocks[block]))) as usize;
    }
    let found = &blocks[block];
    let (mut row, mut column) = (0, 0);
    if let Kind::Table { rows, .. } = &found.kind {
        let at = byte.checked_sub(found.src.start)?;
        row = rows.partition_point(|row| row.first().is_some_and(|cell| cell.src.start <= at)).checked_sub(1)?;
        column = rows[row].iter().position(|cell| !cell.missing && cell.src.start <= at && at <= cell.src.end)?;
    } else {
        let line = found.src.start.min(byte)..found.src.start.max(byte);
        if byte < found.src.start && source.get(line)?.contains(['\n', '\r']) {
            return None;
        }
    }
    let target = Target::new(source, found, row, column, syntax)?;
    (byte <= target.all().end).then(|| Place { block, row, column, offset: target.to_text(byte) })
}

fn is_text(block: &Block) -> bool {
    matches!(block.kind, Kind::Paragraph(_) | Kind::Heading { .. })
}

/// Makes text from elsewhere fit in a cell, which can't have line breaks or bare pipes.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut breaks = false;
    for c in text.trim_end_matches(['\r', '\n']).chars() {
        // However many there are, line breaks become one space.
        if std::mem::replace(&mut breaks, matches!(c, '\r' | '\n')) && breaks {
            continue;
        }
        match c {
            '\r' | '\n' | '\t' => out.push(' '),
            '|' if !out.ends_with('\\') => out.push_str("\\|"),
            c => out.push(c),
        }
    }
    out
}
