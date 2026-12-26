# Editing Code Blocks in the Preview Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Type in fenced code blocks of the preview, start and leave them there, and choose their language.

**Architecture:** The model records where each line of code starts in the source. A new `listing.rs` turns keys into a
`Change` that the app sends to Scintilla, as `flow.rs` does for text. The bar of the tables gets buttons for code, and
the font list becomes a list for any names.

**Tech Stack:** Rust, `pulldown-cmark`, Scintilla, Direct2D. Nothing new.

**Spec:** `docs/superpowers/specs/2026-12-26-edit-code-in-preview-design.md`

## Global Constraints

- An edit in the preview must never change text elsewhere in the file. Line ends (CRLF or LF) are kept.
- What is typed in code stays exactly that: no `\`, no marks. The code shown after an edit is the code expected.
- Letters go straight to Scintilla and never wait for the parser.
- Rules live in `core/` with unit tests; the preview only draws and passes on input.
- Listings are laid out in parts of 100 lines (`CODE_CHUNK_LINES`); nothing may lay out a whole long listing.
- Temporary files go in `E:\Claude\markdown_editor`.

## Review Focus

- Code that contains its own closing marks, typed one by one or pasted: the marks around it grow, the code stays whole.
- Letters typed fast right after Enter made a block, while the preview still shows the old text: they go in the code,
  not after the language.
- Spaces at the start of a line in a quote or list, where markdown would take them for the block's own indent.
- Backspace, Delete and selections where a long listing is split into parts: nothing special may happen there.
- A block that isn't closed, or is empty, at the very end of the file, with and without a last line break.

## Tasks

### Task 1: Places of code (`core/src/model.rs`)

**Produces:** `pub struct CodeLine { pub at: usize, pub extra: usize }` and `Kind::Code { .., lines: Option<Vec<CodeLine>> }`.
`at` is where the letters of a line start, from the start of the block; the first `extra` spaces shown aren't in the
source (part of a tab). `None`: can't be edited (four spaces, front matter). Empty: the source has no line yet.
`block.src` of each part starts at its first line.

- [ ] Tests in `core/tests/places.rs`: plain, CRLF, quote, item, empty lines, tab in an item, empty block, not closed,
  parts of a long listing, four spaces and front matter; random documents where every line equals its source.
- [ ] Implement, and commit.

### Task 2: Rules (`core/src/listing.rs`)

**Produces:**

```rust
pub struct Listing<'a> { .. }
impl<'a> Listing<'a> {
    pub fn new(source: &'a str, blocks: &'a [Block], block: usize, eol: &'a str) -> Option<Listing<'a>>;
    pub fn blocks(&self) -> Range<usize>;                       // its parts
    pub fn to_source(&self, at: Point) -> usize;
    pub fn find(&self, byte: usize) -> Point;
    pub fn end(&self) -> Point;
    pub fn text(&self) -> String;
    pub fn language(&self) -> &'a str;
    pub fn replace(&self, from: Point, to: Point, new: &str) -> Change;
    pub fn enter(&self, from: Point, to: Point) -> Change;      // keeps the indent
    pub fn indent(&self, from: Point, to: Point, width: usize, inward: bool) -> Change;
    pub fn set_language(&self, name: &str, caret: usize) -> Change;
    pub fn leave(&self) -> Change;                              // a paragraph below
    pub fn remove(&self) -> Change;                             // an empty block becomes an empty paragraph
    pub fn unwrap(&self) -> Change;                             // normal text
}
```

`cells::find` also finds places in code. `Page::start_code(at: Point, language: &str) -> Option<Change>` turns a
paragraph such as `` ```rust `` into a block. `Page::back_to_code(block) -> Option<Change>` removes an empty paragraph
below code.

- [ ] Tests in `core/tests/listing.rs` with `¦`, `«»` for each function, in plain blocks, items and quotes; each point of
  the Review Focus; random blocks and edits that compare the code shown, and all other blocks, with what is expected.
- [ ] Implement, and commit.

### Task 3: Typing in the program (`src/viewer.rs`, `src/viewer/editing.rs`, `src/app/preview_editing.rs`, `src/app/code_editing.rs`)

**Produces:** `App::in_code()`, `App::edit_code(impl FnOnce(&Listing, Point, Point) -> Option<Change>)`; `text_at` also gives
code; `joined(doc, a, b)`: two blocks that a selection can go across.

- [ ] A script `run/code.py keys|enter|start|leave|long|marks|commands|undo`, failing first.
- [ ] Implement every key of the design's table, scrolling sideways, commands, fast typing. Commit.

### Task 4: The bar and the list of languages (`src/viewer/editing.rs`, `src/font_picker.rs` → `src/picker.rs`)

**Produces:** `picker::pick(owner: HWND, below: RECT, look: &Look, list: &List, chosen: Option<usize>) -> Result<Option<Picked>>`
with `enum Picked { Item(usize), Typed(String) }`.

- [ ] `run/code.py bar|language`, failing first. Implement. The font lists must still work (`behave.py`). Commit.

### Task 5: Everything together

- [ ] README. All tests, clippy, all scripts, pictures in light and dark, speed in a file of 1 MB.
- [ ] A review by a fresh reviewer, fix what it finds, pull request.
