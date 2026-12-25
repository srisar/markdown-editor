# Editing Text in the Preview Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Type in paragraphs, headings, list items and quotes of the preview, with Enter, Backspace, Tab and selections
that work across them.

**Architecture:** The model records where the letters of all text came from, as it does for cells. `typing.rs` holds the
rules within one piece of text (cells included), `flow.rs` those between blocks. Both turn text into a `Change` that the
app sends to Scintilla. The preview shows Scintilla's caret.

**Tech Stack:** Rust, `pulldown-cmark`, Scintilla, Direct2D. Nothing new.

**Spec:** `docs/superpowers/specs/2026-12-25-edit-text-in-preview-design.md`

## Global Constraints

- An edit in the preview must never change text elsewhere in the file. Line ends (CRLF or LF) are kept.
- Letters go straight to Scintilla and never wait for the parser.
- Rules about text live in `core/` with unit tests; the preview only draws and passes on input.
- Temporary files go in `E:\Claude\markdown_editor`.

## Review Focus

- Text that would become a list, heading, code or rule because of an edit: escaped, never silently converted.
- Enter or a selection that ends inside bold text or a link: both halves keep their look.
- Paragraphs wrapped over several lines, also in quotes and lists: joining and splitting keeps the right prefixes.
- A block directly below without an empty line: it must not be swallowed by the text above.
- The caret in an empty paragraph when the text is undone, saved or changed in the editor pane: no crash, no stray text.

## Tasks

### Task 1: Places for all text (`core/src/model.rs`)

**Produces:** `Rich.pieces: Vec<Piece>` (moved from `Cell`), `Rich::snap`, `open_place(source, caret) -> Option<usize>`,
`parse_open(source, syntax, open: Option<usize>) -> Document`.

- [ ] Tests in `core/tests/places.rs`: pieces of paragraphs, headings of both kinds, items, quotes, breaks, CRLF; HTML has none;
  random documents where exact pieces equal their source. `parse_open` for an empty line, half marks, empty items and code.
- [ ] Implement: a line break is one piece with the prefix after it; an open line is parsed with U+2060 in it, which is taken out again.

### Task 2: Rules within text (`core/src/typing.rs`, from `cells.rs`)

**Produces:** `Target::new(source, block, row, column, syntax)` for cells and text (row and column 0), the methods it has now,
`Target::halves(from, to) -> (String, String)`, `cells::find` for both.

- [ ] Tests in `core/tests/typing.rs`: typing, deleting and marks in each kind of text; escapes; `# `, `- `, `1. `, `> ` take effect at the space.
- [ ] Implement. All tests of cells keep passing.

### Task 3: Rules between blocks (`core/src/flow.rs`)

**Produces:** `Page { source, blocks, syntax, eol }` with `enter`, `backspace`, `delete_after`, `replace(from, to, text)`,
`paste`, `indent`, `line_break`, `toggle_mark`, `unwrap`, each giving `Option<Change>`; `Point { block, offset }`.

- [ ] Tests in `core/tests/flow.rs`: every key of the design's table, in every kind of text; random documents and edits,
  checking the text shown, the caret, and that other blocks stay the same.
- [ ] Implement.

### Task 4: The preview and the app

**Files:** `src/viewer.rs`, `src/viewer/editing.rs`, `src/app.rs`, `src/app/preview_editing.rs` (shared and text), `src/app/table_editing.rs` (tables).

- [ ] Caret, selection and typing in text; arrows between blocks; keys; toolbar, menus and clipboard; clicks below the text.
- [ ] Scripts in `E:\Claude\markdown_editor\run`: every key, mouse, toolbar, all views, undo to the saved file, a document from nothing, 1 MB.

### Task 5: Finish

- [ ] README; pictures in light and dark; whole test suite; fresh review of the branch; fix; pull request.
