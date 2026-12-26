# Two-row toolbar implementation plan

**Goal:** the toolbar of [the design](../specs/2026-12-26-two-row-toolbar-design.md).

**Constraints:** no new dependencies; lines up to 120 characters; no `cargo fmt`; tests first.

**Review focus:** a window 420 pixels wide; other screen scales; a click on a grey button; the grid when the window loses
the focus; a table in a quote, a list or code; the caret that leaves the preview.

- [x] **1. Core.** `new_table(columns: usize, rows: usize, eol)` where `rows` counts the title row, and
  `Settings::toolbar: bool`, on by default, written as `toolbar=1`. Tests in `core/tests/blocks.rs` and `settings.rs`.
- [x] **2. Layout.** `toolbar::fit(widths, starts, limit, gap, line, more) -> Fit { places, more }`: tests for all that
  fits, for what doesn't, and that the "…" button itself fits.
- [x] **3. Toolbar.** `toolbar::State` (view, heading, can type, in table, in code, undo, redo, second row) decides the
  buttons and which are grey. Moved out of `app.rs`: making, drawing and finding buttons. Commands `ALERT_MENU`,
  `MORE_MENU`, `MORE_INSERT_MENU` and `TOOLBAR`. The tip. Script `bar.py` for the real window.
- [x] **4. Table grid.** `table_grid::pick(owner, below, look) -> Option<(usize, usize)>`, command `TABLE_SIZE`.
- [x] **5. Finish.** README, all tests, light and dark pictures, 150% scale, a separate review, pull request.
