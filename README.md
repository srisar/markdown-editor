# Markdown Editor

A fast, native markdown editor for Windows, written in Rust. The editor is
[Scintilla](https://www.scintilla.org); the preview is drawn directly with Direct2D, without a browser.

## Tables

Click in a table of the preview to type in it. The bar above it aligns a column, and has a menu to add, move and
delete rows and columns, which a right click shows as well.

| Key | Does |
| --- | --- |
| Tab, Shift+Tab | Next or previous cell; after the last one, adds a row |
| Enter | The cell below; in the last row, adds a row |
| Shift+Enter | A line break in the cell |
| Ctrl+Enter | Adds a row below |
| Alt+arrows | Moves the row or column |
| Esc | Leaves the table |

## Build

Needs Rust and the Visual Studio C++ build tools.

```bash
cargo build --release
./target/release/markdown-editor.exe notes.md
```

The result is a single `.exe` that also runs without being installed.

## Test

```bash
cargo test
```

## Installer

Every pull request builds an installer, which you can download from the run's page on GitHub.
To release a version, set `version` in `Cargo.toml` and merge that, then push a matching tag:

```bash
git tag v0.1.0
git push origin v0.1.0
```

The installer is then attached to a new GitHub release. It installs for the current user, without
administrator rights. Its script is `installer/markdown-editor.iss`.

## Layout

- `core/`: everything that doesn't need a window: parsing, editing rules, encodings, links, settings.
- `src/app.rs`: main window, files and commands. `src/commands.rs`: shortcuts. `src/menu.rs`: menus.
  `src/clipboard.rs`: copying and pasting.
- `src/dialog.rs`: windows and controls in the program's own look, used by `src/link_box.rs` and
  `src/settings_window.rs`. `src/font_picker.rs`: the searchable list of fonts.
- `src/viewer.rs`: the preview. `src/sci.rs`: the connection to Scintilla.
- Typing in the preview's tables: `core/src/cells.rs` and `core/src/table.rs` have the rules,
  `src/viewer/editing.rs` the caret and the bar, `src/app/table_editing.rs` the keys and commands.
- `vendor/`: Scintilla's source code.

Settings are kept in `%APPDATA%\Markdown Editor\settings.txt`; set `MARKDOWN_EDITOR_CONFIG` to use another folder.
`--measure-startup <report> [file]` writes the milliseconds until the editor and the preview were drawn, then closes.
