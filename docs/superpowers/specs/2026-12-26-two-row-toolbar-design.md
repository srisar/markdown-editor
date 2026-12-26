# A toolbar with two rows

Status: approved on 2026-12-26.

## Why

The toolbar has one row for menus, text styles, a few things to insert and the views. Numbered lists, tasks, tables,
code blocks and more can only be found in the Insert menu, and in a narrow window buttons disappear.

## What it looks like

The first row is about the window and the document, the second about what goes into it. A thin line is between groups.

| Row | Groups |
| --- | --- |
| 1, left | File, Edit, View · New, Open, Save · Undo, Redo · Find, Replace |
| 1, right | Editor, Split, Preview, as icons. The current one is highlighted |
| 2 | Heading list, bold, italic, strikethrough, inline code · bulleted, numbered, task list · quote, alert ▾, code block · link, picture, table ▾, footnote, horizontal line |

- **The Insert menu goes.** Alt+I still opens the same list as a menu, below the second row.
- **Table** opens a grid of 10 by 8 squares. The mouse or the arrow keys choose the columns and rows, with the title row
  counted, and a click or Enter inserts the table. Esc closes it. The menus open the same grid.
- **Alert** opens a menu with the five kinds.
- **Tips.** A small box beside the mouse has the name of a button and its shortcut. The status bar doesn't any more.
- **Narrow windows.** In both rows, buttons that don't fit go into a "…" menu at the end of the row.
- **What can't be used is grey**: Undo and Redo without anything to undo; the second row in Preview only until the caret
  is in the text; and in a table or code of the preview, what does nothing there. Rows never move because of this.
- **View > Formatting toolbar** hides the second row. The choice is kept.

Find and Replace open the search box that there is now. Showing which styles the caret is in is not in this step.

## Approaches

1. **Go on with the toolbar that the program draws** (chosen). It has the program's colours and font already.
2. Windows' own toolbar control. It has tips and a "…" menu, but its dark colours and fonts don't match.
3. A ribbon as in Word. Much more height for the same buttons.

## How

- `src/toolbar.rs`: which buttons there are, where they go, drawing them, and the tip. `src/app.rs` only asks for the
  button at a place. Where buttons go is plain arithmetic, with unit tests.
- `src/table_grid.rs`: the grid, a small window like the list of fonts.
- Icons come from the icon font that Windows 11 has, or the older one of Windows 10. A numbered list and a footnote are in
  neither, so these are drawn.
- `core`: a setting `toolbar`, and `new_table(columns, rows, eol)`.
