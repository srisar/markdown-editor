# A second toolbar row for every kind of file

Approved on 2026-12-28.

## Why

The second row of the toolbar was only there for markdown. With several files open, going from markdown to a text or
code file moved the row of tabs up by one row, and going back moved it down again. A click on the next tab then missed.

## What

The second row is there for every kind of file, always with the same height, so the tabs stay where they are. What is
in it depends on the file:

| File | Groups |
|---|---|
| Markdown | Style, Text, Lists, Blocks, Insert, as before |
| Code | Language · Lines: comment, duplicate, move up, move down · Blocks: fold all, unfold all, matching bracket · Go to: line · Show |
| Plain text | Type · Lines: sort, remove duplicates, remove empty lines, remove spaces at the ends, move up, move down · Text: UPPER CASE, lower case, date and time · Go to: line · Show |

- **Show** has switches for wrapping long lines, line numbers, spaces and line ends, and the minimap. They are lit
  while they are on.
- The first button has the name of the language, or "Plain text". It opens the same list as the status bar, below the
  button.
- What does nothing is grey, such as Comment in a language without comments, or folding in one that doesn't fold.
- An arrow at the right end of the first row hides or shows the second one. **View > Row with tools** and
  **Settings > Toolbar** do the same.
- It is one switch for all kinds of files. With one for each, the tabs would move again. The setting keeps its name in
  the settings file (`toolbar`), so who has hidden the row for markdown has it hidden everywhere.
- Buttons that don't fit are behind the button for more, with a tick at switches that are on.

## Not part of it

Choosing which buttons there are, and new tools: everything here already is in a menu.

## Approaches

1. **The same row with other buttons** (chosen). The tabs never move, and tools that were only in menus can be seen.
2. The tabs above the toolbar, or in the title bar. They would stay in place too, but the toolbar would still jump
   below them together with the text, and there would be nothing useful for text and code.
3. An empty row for other files. It takes room for nothing.

## How

- `src/toolbar.rs`: `State` gets the kind of the document and the switches instead of `plain`. `second_row` chooses
  between `text_buttons` (markdown), `code_buttons` and `plain_buttons`. The buttons at the right end can be several
  groups now: the views, only for markdown, and the arrow.
- `src/app.rs`: fills in the state for every kind of file, and again after one of the switches has changed.
- `src/app/plain_text.rs`: the list of languages opens where it was asked for.
- `src/commands.rs`: `TOOLBAR` and the button for more aren't only about markdown any more.
