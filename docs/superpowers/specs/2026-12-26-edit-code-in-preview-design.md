# Editing code blocks in the preview

Status: approved on 2026-12-26.

Step 3, the last one, of [editing in the preview](2026-12-25-edit-in-preview-design.md). Step 2 is
[editing text](2026-12-25-edit-text-in-preview-design.md). The test for failure is the same: an edit in the preview must
never change text elsewhere in the file.

## Why

After steps 1 and 2, code blocks are the one common thing in a document that sends you back to the editor. They can't
be started in the preview either: three backticks stay three letters, and the Code block command loses the caret.

## What you can do

- Click in a code block and type. What you type is code: nothing is read as markdown, and nothing gets a `\`.
- Start one by typing three backticks, a language if you like, and Enter. Or with the Code block command.
- Choose the language, and copy the code, in a bar above the block that has the caret:

```text
 ┌──────────────────────────────────┐
 │ Rust ▾                    ⧉ Copy │
 └──────────────────────────────────┘
 ┌──────────────────────────────────┐
 │ fn main() {                      │
 │     println!("Hello");|          │
 │ }                                │
 └──────────────────────────────────┘
```

| Key | Does |
| --- | --- |
| Enter | A new line, indented like the one above |
| Tab, Shift+Tab | Adds or removes one indent, at the caret or for all selected lines. Uses the code block settings |
| Ctrl+Enter | A new paragraph below the block |
| Down or Right at the end | The text below. If there is none, a new paragraph |
| Backspace in an empty block | Removes the block |
| Backspace at the start, Delete at the end | Nothing, so that code and text don't run into each other |
| Ctrl+A | All of the code. Pressed again, the whole document |
| Home | The first letter of the line. Pressed again, the start of the line |
| Esc | Leaves the code; the arrow keys scroll again |

- Colours follow while typing. Numbered and wrapped lines work as set. Code that doesn't wrap scrolls sideways to
  keep the caret in view.
- The language list can be searched, like the one for fonts, and starts with "Plain text". A name that isn't in it can
  be typed, such as `mermaid`.
- Pasted text goes in as it is. Pictures can't be pasted into code.
- Bold, links, headings and lists do nothing in code. The Code block command turns the block into normal text. A new
  table or line goes below the block.
- Backspace in an empty paragraph below a code block removes it, and puts the caret at the end of the code.

Not in this step:

- Front matter, HTML, and code that is only marked by four spaces. They are still changed in the editor.
- Closing brackets by themselves, and suggestions.
- A selection that starts in code and ends outside it, or the other way round, can only be copied, as now.

## Approaches

1. **Go on with what text and tables use** (chosen). Every letter of the code knows its place in the source, edits go
   to Scintilla, and the preview shows its caret. One undo history, and moving, selecting and clicking exist already.
   Tab and Enter have to be written for the preview.
2. A small Scintilla editor over the block. Indenting would come for free, but it would have a second text and a second
   undo history to keep in step, and fonts, wrapping and scrolling that don't match the page around it.
3. A click jumps to the code in the editor pane. The least work, but in the Preview view there is no editor pane, and it
   is what these steps are meant to end.

## How it works

- **Places.** The parser says exactly where each line of code is, without the `> ` or spaces before it. This was checked
  for lists, quotes, CRLF, empty lines and tabs. `Kind::Code` keeps these places, as text does now. Until now the place
  of a part of a long listing was only estimated.
- **Long listings** stay split into parts of 100 lines, so that only the visible parts are laid out. The caret and
  selections go across the parts as if they were one.
- **Rules** go in a new `core/src/listing.rs`, without any window code: typing, new lines, indenting, language, leaving.
  Between lines they write the `> ` or spaces that the block's place needs.
- **Code that looks like its own end.** If a line such as three backticks is typed or pasted in a block that starts with
  three, the marks around the block become four. So the code stays code, and nothing in it changes.
- **Special blocks.** An empty block has no line in the file yet, so the first letter adds one. A block without an end
  goes on to the end of the document, and Ctrl+Enter gives it one.
- **The bar** is the one of the tables with other buttons. The language list is the font list, made to take other names.

### In the file

- Typing changes only the letters typed. Only the language, and the marks when they must be longer, change around them.
- New blocks use three backticks and the language from the settings. Existing `~~~` blocks keep their marks.
- Indenting with tabs or spaces follows the settings. CRLF and LF files keep their line ends.

## Tests

- Unit, in `core/`: places for every kind of block above; every key in the table, in plain blocks and in lists and
  quotes; random blocks and edits, where the code shown must be the code expected and all other blocks must stay the
  same byte for byte.
- In the program: every key, the mouse, the bar and the language list, copy and paste, light and dark, wrapped and not,
  undo back to the saved file, a listing of 1000 lines, and speed in a file of 1 MB.
- The tests for text and tables must keep passing.

## Our own choices, open to correction

- Enter always adds a line. Ctrl+Enter or the Down key leaves the block, as in Typora.
- Backspace at the start of code does nothing, instead of turning the block into text.
- Front matter, and code marked by four spaces, stay read-only in the preview.
