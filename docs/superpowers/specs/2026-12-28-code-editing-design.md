# Editing code

Status: asked for on 2026-12-28, on the branch of [source code with colours](2026-12-28-source-code-design.md).

## Why

Source files have colours now, but writing in them is still like writing plain text. This adds what helps with every
language and needs no knowledge of the project.

## What it does

All of it is only for documents that are code. Markdown and plain text stay as they are.

- **Matching brackets.** With the caret beside `()`, `[]` or `{}`, that bracket and its partner get a box. One without
  a partner gets a red one. Brackets in text and comments are left alone. Ctrl+M goes to the partner.
- **Comment lines.** Ctrl+/ makes comments of the selected lines, or of the line with the caret, and turns them back.
  The marks are those of the language; HTML, XML and CSS get a pair around the lines, and scripts in a page get `//`.
- **Indentation.** Enter after an opening bracket, and after `:` in Python, Nim and YAML, starts a deeper line. Between
  two brackets, the closing one goes to a line of its own. A closing bracket at the start of a line moves below the line
  that opened it. Files keep their own width of indentation, or their tabs.
- **Quotes.** `'` doesn't close itself in languages where it often stands alone, such as Rust.
- **Folding.** Arrows beside the line numbers hide and show blocks. Ctrl+Shift+[ folds and Ctrl+Shift+] unfolds the block
  with the caret; View > Folding also has all of them. Going to a hidden place shows it. Batch files and Makefiles have
  no folding. What is folded is forgotten when the file is closed.

Not in this step: completion, formatting, several carets by shortcut, and lines that show the levels of indentation.

## Approaches

1. **Scintilla for finding and hiding, our own rules for writing** (chosen). Scintilla knows which bracket belongs to which,
   leaving out those in text and comments, and Lexilla knows the blocks.
2. Everything by our own rules. Nothing more to gain, and much slower in long files.

## How

- `core/src/comments.rs`: the marks of each language, and which changes to lines make or remove comments.
- `core/src/indent.rs`: the indentation a file uses, and what Enter writes.
- `src/app/source.rs`: the commands and keys. `src/code_colours.rs`: options and looks for folding and brackets.
