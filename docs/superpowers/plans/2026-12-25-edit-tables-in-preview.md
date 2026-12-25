# Editing tables in the preview: plan

> Built in one session by the author of the design, task by task, tests first.

**Goal:** type in and change tables directly in the preview.

**Architecture:** Scintilla keeps the text and the caret. The model says which source each letter of a cell came
from. Rules about cells and tables are functions from source to a `Change` in `core/`; the app applies them; the
preview draws the caret and the table bar and reports clicks.

**Tech Stack:** Rust, Win32, Scintilla, Direct2D, pulldown-cmark 0.13.

**Spec:** `docs/superpowers/specs/2026-12-25-edit-in-preview-design.md`

## Global constraints

- An edit never changes bytes outside its table; typing never changes bytes outside its cell.
- No new dependencies. Places in the source are relative to their block, so unchanged blocks still compare equal.

## Review focus

1. A row with more cells than the header: its hidden cells must survive every table command. (Task 2)
2. A row with fewer cells: typing in the missing cell completes the row. (Tasks 2, 3)
3. Deleting or typing at the edge of bold text must not leave visible `**`. (Task 2)
4. A key or click while a parse is running must not land in the wrong place. (Task 3)
5. Undo that lands outside a table must leave the preview usable, and undo must keep working. (Task 3)

### Task 1: places in the source

**Files:** `core/src/model.rs`, `core/tests/cells.rs`

**Produces:** `Kind::Table { align, rows: Vec<Vec<Cell>> }`; `Cell { rich: Rich, src: Range<usize>, missing: bool, pieces: Vec<Piece> }`;
`Piece { text: Range<usize>, src: Range<usize> }` (equal lengths: letter by letter; otherwise one step).

- [ ] Tests: every piece's source for plain text, bold, code with `\|`, `\|`, `&amp;`, `<br>`, a picture, `==x==`, smart
  quotes, empty and missing cells, tables in quotes and lists; random documents: pieces in order, cover the text, and
  letter-by-letter pieces equal their source.
- [ ] Implement, run all core tests, commit.

### Task 2: editing cells and tables

**Files:** `core/src/cells.rs`, `core/src/table.rs`, `core/tests/cells.rs`, `core/tests/table.rs`

**Produces:**
- `cells::to_source(cell, offset, side) -> usize`, `cells::to_text(cell, source, byte) -> usize`, `cells::find(blocks, byte) -> Option<Place>`
- `cells::insert(source, table, place, selection, text, syntax) -> Change`, `cells::delete(...) -> Change`
- `table::Action`, `table::apply(source, block, row, column, action) -> Option<Change>`

- [ ] Tests: typing and deleting at every edge in bold, code, links and escapes; each action, in quotes and lists, with uneven rows
  and extra cells; property: text outside the table is the same byte for byte, and the table still parses to the expected cells.
- [ ] Implement, run all core tests, commit.

### Task 3: caret and typing in the preview

**Files:** `src/viewer.rs`, `src/app.rs`, `src/table_editing.rs`

- [ ] Clicks, letters, Backspace, Delete, arrows, Home, End, Tab, Enter, Shift+Enter, Esc, selecting, clipboard, undo, styles, links, input methods.
- [ ] Script `cell.py` drives the program through each of them and compares the file's text.

### Task 4: table bar and menu

**Files:** `src/viewer.rs`, `src/app.rs`, `src/commands.rs`, `README.md`

- [ ] The bar with alignment, More actions and the bin; the right-click menu; Alt+arrows and Ctrl+Enter; Insert, Table.
- [ ] Script checks every entry; pictures in light and dark; earlier scripts; release build; pull request.
