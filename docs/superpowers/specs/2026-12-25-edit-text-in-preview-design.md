# Editing text in the preview

Status: approved on 2026-12-25.

Step 2 of [editing in the preview](2026-12-25-edit-in-preview-design.md). Its goals and its test for failure
apply here too: an edit in the preview must never change text elsewhere in the file.

## What changes from the approved steps

Enter and Backspace between paragraphs were planned for step 3. They move into this step: a page where you
can type but not start a new line doesn't feel like a document. Step 3 keeps typing inside code blocks.

## What you can do

- Click in a paragraph, heading, list item or quote, and type.
- Select across several of them, then type, delete, cut, paste or format.
- Click below the last text, or in an empty document, and start writing. So a whole document, with its first
  table, can be made in the Preview view.
- Use the toolbar, the Edit and Insert menus, and their shortcuts at the caret, as in the editor.

| Key | Does |
| --- | --- |
| Enter | New paragraph. In a list, a new item. After a heading, normal text |
| Enter in an empty item or quote line | Ends the list or quote, or goes out one level |
| Enter in an empty paragraph | Nothing, as markdown can't hold empty paragraphs |
| Shift+Enter | A line break in the same paragraph |
| Backspace at the start | Heading, item or quote: becomes normal text. Paragraph: joins the one above |
| Delete at the end | Joins the paragraph below |
| Tab, Shift+Tab | In a list, moves the item in or out one level. Elsewhere nothing |
| Arrows, Home, End, Ctrl+arrows, with Shift | Move or select, also from one block to the next and into tables |
| Esc | Leaves the text; the arrow keys scroll again |

- A click on a link puts the caret there. Ctrl+click opens it, as in Word and as in our tables. Links in text
  that can't be edited still open with a click.
- Marks that are typed work: `# `, `- `, `1. `, `> ` and `[ ] ` at the start of a paragraph take effect at the
  space, and `**a**` when it is closed. Undo brings back what was typed.
- Pasted text keeps its paragraphs, and is read as markdown.
- Copied text keeps its marks for pasting in the preview; other programs get plain text.
- What isn't shown between paragraphs, such as comments and link definitions, stays when they are joined.

Not in this step: code blocks, HTML, front matter and the titles of alerts. They can be selected and copied as now.
Formulas, pictures and footnote numbers are one step for the caret and can be deleted. A selection that starts or
ends in a table cell or a code block, and goes beyond it, can only be copied.

## Approaches

1. **Extend what tables use** (chosen). Every letter knows its place in the source, edits go to Scintilla, and
   the preview shows its caret. One undo history, and most of the rules exist and are tested.
2. A text box over the paragraph that was clicked. Easier, but it can't select across paragraphs, and it would need
   its own fonts, undo and wrapping.
3. A rich document of our own, written out as markdown. Already turned down: it rewrites the user's formatting.

## How it works

- **Places.** Paragraphs and headings record their pieces as cells do now. A line break in the source that shows as a
  space, with the `> ` or spaces after it, is one step for the caret. Text without a place, from HTML, can't be edited.
- **One set of rules.** `core/src/cells.rs` is split: what is true for all text (places, marks, deleting, typing over)
  moves to its own file, and cells keep what is about pipes. Rules between blocks go in a new `core/src/flow.rs`.
- **What you see is what you typed.** After working out an edit, the rules parse the blocks it touches and compare
  them with what should be shown. If the text would turn into something else, it is escaped. Example: deleting "a"
  from "a- b" gives `\- b`, not a list. Marks typed on purpose, with their space, are the only exception.
- **Half-typed marks.** `#`, `-` or `1.` alone already count as a heading or list for markdown. Until the space is
  typed, the preview shows the line as plain letters.
- **The empty paragraph.** Markdown has none, so after Enter the preview adds one by itself while the caret is on that
  empty line. Leaving it takes it away again; the file keeps at most an empty line.
- **Speed.** As with tables: keys go straight to Scintilla, parsing stays in the background, and only blocks that
  changed are laid out again. The comparison above looks only at the blocks around the caret, not the document.

### In the file

- Typing changes only the letters typed, plus `\` where needed. Paragraphs wrapped over several lines stay wrapped.
- Enter writes an empty line between paragraphs, with the `> ` or spaces its place needs. New items use the mark of
  the item above; new tasks are not ticked. Items below keep their numbers in the file; the preview counts on by itself.
- Shift+Enter writes two spaces and a line break. In a heading it does nothing, as that has only one line.
- CRLF and LF files keep their line ends.

## Tests

- Unit, in `core/`: places for every kind of text; every key in the table above in paragraphs, headings of both kinds,
  nested lists, tasks, quotes and alerts; random documents and random edits, where all other blocks must stay the same
  byte for byte and the text shown must be the text expected.
- In the program: every key, the mouse, the toolbar and the Insert menu, light and dark, all three views, undo back to
  the saved file, writing a document from nothing in the Preview view, and speed in a file of 1 MB.
- The table tests must keep passing.

## Our own choices, open to correction

- Links need Ctrl+click in text you can edit.
- Enter in the middle of a heading makes the rest normal text.
- A click is enough to start editing. There is no switch for "read only".
