# Developing Markdown Editor

Markdown Editor is written in Rust with plain Win32, through Microsoft's `windows` crate. The editor is
[Scintilla](https://www.scintilla.org), built from source; the preview is drawn directly with Direct2D and DirectWrite.
There is no browser and no user interface framework in it.

## Build

Needs Rust and the Visual Studio C++ build tools.

```bash
cargo build --release
./target/release/markdown-editor.exe notes.md
```

The result is a single `.exe` that also runs without being installed.

The first build also compiles Scintilla, so it takes longer than the next ones.

## Test

```bash
cargo test
```

`cargo test -- --ignored` also runs the test that needs the internet.

## Things to know

- The guide behind F1 is `assets/help.md`. When a shortcut changes, change it there too.
- **Help > Check for updates** asks GitHub for the last release of this repository.
- `src/default_app.rs` and `installer/markdown-editor.iss` tell Windows the same about the files the program opens. A test
  compares them.
- `THIRD-PARTY.txt` has the licences of the crates that end up in the program. Update it when those change.
- `vendor/README.md` says where Scintilla and the icons come from, and what was changed.

## Installer and releases

Every pull request builds an installer, which you can download from the run's page on GitHub.
To release a version, set `version` in `Cargo.toml` and merge that, then push a matching tag:

```bash
git tag v1.2.3
git push origin v1.2.3
```

The installer is then attached to a new GitHub release. It installs for the current user, without
administrator rights. Its script is `installer/markdown-editor.iss`.

## Layout

- `core/`: everything that doesn't need a window: parsing, editing rules, encodings, links, settings.
- `src/app.rs`: main window, files and commands. `src/commands.rs`: shortcuts. `src/menu.rs`: menus. `src/menu_bar.rs`: going
  from one open menu to the next.
  `src/clipboard.rs`: copying and pasting.
- `src/toolbar.rs`: the toolbar and its styles, painted with `src/canvas.rs`. `src/gloss.rs`: the glossy menus, lists
  and buttons. `src/find_bar.rs`: the bar for Find and Replace; `src/app/finding.rs` has what it does.
  `src/icons.rs`: the icons. `src/table_grid.rs`: the squares for the size of a new table.
- `src/default_app.rs`: what Windows has to know to open files with the program.
- `src/about.rs`: the window about the program. `src/updates.rs` and `core/src/update.rs`: looking for a newer version.
- `src/dialog.rs`: windows and controls in the program's own look, used by `src/link_box.rs` and
  `src/settings_window.rs`. `src/picker.rs`: the searchable list of fonts and languages.
- `src/viewer.rs`: the preview. `src/sci.rs`: the connection to Scintilla.
- Typing in the preview: `core/src/typing.rs` has the rules within a text, `core/src/flow.rs` those between paragraphs,
  `core/src/cells.rs` and `core/src/table.rs` those of tables, and `core/src/listing.rs` those of code.
  `src/viewer/editing.rs` has the caret and `src/viewer/bar.rs` the bar. The keys and commands are in
  `src/app/preview_editing.rs`, `src/app/table_editing.rs` and `src/app/code_editing.rs`.
- `assets/`: the guide, and the program's icon. `icon.svg` is the drawing; `app.ico` has every size, with the small ones drawn
  separately so that they are sharp. `build.rs` puts it into the program.
- `vendor/`: Scintilla's source code, and the font with the icons.

Settings are kept in `%APPDATA%\Markdown Editor\settings.txt`; set `MARKDOWN_EDITOR_CONFIG` to use another folder.
`--measure-startup <report> [file]` writes the milliseconds until the editor and the preview were drawn, then closes.
