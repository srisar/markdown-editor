# Markdown Editor

A fast, native markdown editor for Windows, written in Rust. The editor is
[Scintilla](https://www.scintilla.org); the preview is drawn directly with Direct2D, without a browser.

## Build

Needs Rust and the Visual Studio C++ build tools.

```bash
cargo build --release
./target/release/markdown-editor.exe notes.md
```

The result is a single `.exe` that needs no installation.

## Test

```bash
cargo test
```

## Layout

- `core/`: everything that doesn't need a window: parsing, editing rules, encodings, links, settings.
- `src/app.rs`: main window, files and commands. `src/commands.rs`: shortcuts and menus.
- `src/viewer.rs`: the preview. `src/sci.rs`: the connection to Scintilla.
- `vendor/`: Scintilla's source code.

Settings are kept in `%APPDATA%\Markdown Editor\settings.txt`; set `MARKDOWN_EDITOR_CONFIG` to use another folder.
`--measure-startup <report> [file]` writes the milliseconds until the editor and the preview were drawn, then closes.
