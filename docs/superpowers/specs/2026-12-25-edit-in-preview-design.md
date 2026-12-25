# Editing in the preview, starting with tables

Status: approved on 2026-12-25.

## Why

Writing raw markdown is hard for most people, and tables are the worst of it. The preview should feel
like an office document: click, type, done. Typora is the model. The raw editor stays for those who want it.

## Goals

- Type directly in the preview. Both sides show the same document and stay in step.
- The file stays plain markdown. An edit changes only the place it is about.
- One undo history for both sides.
- As fast as the editor is now.

Not goals: a file format of our own, page layout, merged cells or other things markdown tables can't hold.

It has failed if an edit in the preview ever changes text elsewhere in the file.

## Approaches

1. **Type in the formatted preview** (chosen). Most work, but never shows raw markdown.
2. Show a block's markdown when it is clicked. Quick to build, but shows `| a | b |` for tables, which is the problem.
3. Keep a rich document and write the whole file out as markdown. Would rewrite the user's own formatting.

## Steps

Each step can be used by itself and has its own pull request.

1. **Tables**: this document.
2. **Text**: paragraphs, headings, list items and quotes, with the toolbar.
3. **Structure**: Enter and Backspace between blocks, new list items, code blocks, new blocks from the Insert menu.

Steps 2 and 3 get a short design each. Until then, only tables can be edited in the preview; other text
can be selected and copied as now.

## Step 1: tables

### Typing

- A click in a cell puts the caret there. The table keeps its look; the cell gets a thin accent border.
- Letters, Backspace, Delete, selecting, cut, copy, paste, undo and redo work as in the editor.
  So do Bold, Italic, Strikethrough, Code and Link, from the toolbar and by shortcut.
- Markdown that is typed works: `**a**` becomes bold. A `|` is written as `\|`, so it can't break the table.
- Pasted text with several lines goes into the cell with its line breaks as spaces.

| Key | Does |
| --- | --- |
| Tab, Shift+Tab | Next or previous cell. In the last cell, Tab adds a row |
| Enter | The cell below. In the last row, adds a row |
| Shift+Enter | A line break inside the cell, written as `<br>` |
| Arrows | Through the text, then on to the next cell |
| Ctrl+Enter | Add a row below |
| Alt+arrows | Move the row or column |
| Esc | Leaves the table |

### Table bar

Shown above the table that has the caret, over the page, so nothing moves when it appears:

    [left] [centre] [right]                         More actions ⋮   [bin]
    ┌──────────────┬──────────────┐
    │ Name         │ Price        │
    ├──────────────┼──────────────┤
    │ Apples       │ 2.50|        │
    └──────────────┴──────────────┘

The three on the left align the column with the caret. The bin deletes the table; undo brings it back.
"More actions", and a right click in a cell, open this menu, drawn like our other menus:

- Add row above, add row below, add column before, add column after
- Move row up, move row down, move column left, move column right
- Delete row, delete column
- Copy table, tidy up the markdown
- Delete table

Entries that can't work are grey, such as moving or deleting the header row.

"Insert, Table" with the caret in the preview's table puts a new one after it, with the caret in its first cell.

### In the file

- Typing changes only the text of that cell.
- Adding, moving, deleting and aligning write that table again, with its columns lined up. Rows with
  missing cells are completed then. Nothing outside the table changes.
- Tables in lists and quotes keep their prefixes (`> `, spaces).

### How it works

- Scintilla keeps the only copy of the text and the only caret. The preview shows that caret and sends its
  edits there. This gives one undo history, and makes the toolbar and the clipboard work without a second version.
- The model remembers for each piece of text which bytes of the source it came from. Checked with the parser:
  it gives exact places for all cells, also for empty ones, escaped pipes and tables in quotes and lists.
  A cell missing at the end of a row has no place; the row is completed before typing in it.
- Text and source can differ in length (`&amp;`, `\|`, typographic quotes). Such a piece is one step for the caret.
- Parsing stays in the background. Keys go straight to Scintilla and never wait for it. A click or an arrow
  key while a parse is running waits for its result, so that it can't land in the wrong place.
- Markdown drops spaces at the end of a cell. The cell with the caret shows them, or the space bar would seem dead.
- Deleting the last letter of bold text removes its marks too.
- All rules about text (places, cells, rows, columns) go in `core/`, with unit tests. The preview only draws and passes on input.

### Tests

- Unit: places for every kind of text, including random documents; every table command, in lists and quotes, with
  uneven rows, and with undo; text outside the table stays the same byte for byte.
- In the program: every key and menu entry, light and dark, typing with an input method, a table of 1,000 rows.

## Our own choices, open to correction

- Enter goes to the cell below, as in a spreadsheet.
- Structural changes line up the table's markdown; typing doesn't.
- Typora's button for choosing a table size from a grid is left out for now, as rows and columns are easy to add.
