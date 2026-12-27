# Markdown Editor

A fast, native markdown editor for Windows, written in Rust. The editor is
[Scintilla](https://www.scintilla.org); the preview is drawn directly with Direct2D, without a browser.

## Toolbar

The first row has the menus, the document, undo, search and the three views. The second row has everything that can be
put into the text, and is grey where that isn't possible. The table button asks for the number of columns and rows.
Buttons that don't fit are behind the "…" at the end of their row.

It has two styles, glossy buttons, with menus and windows to match, and groups with their names, and its icons can have
colours or not. Choose that in the View menu, below the theme, or in **File > Settings > Toolbar**.

While one of the menus is open, the mouse or the left and right arrow keys go to the others.
Alt+F, Alt+E, Alt+V and Alt+H open the menus, and Alt+I a menu with what is in the second row. **View > Formatting toolbar**
hides that row.

## Find and Replace

Ctrl+F opens a bar below the toolbar, and Ctrl+H the same bar with a field for the new text, which
is on a second line in a narrow window. While you type, all matches are marked in the editor and the nearest one is
selected, in the preview too if the caret is there.

| Key | Does |
| --- | --- |
| Enter, Shift+Enter | Next or previous match; in the second field, Enter replaces |
| F3, Shift+F3 | The same from anywhere, also when the bar is closed |
| Alt+C, Alt+W | Match case, whole word |
| Ctrl+Alt+Enter | Replaces all |
| Tab | The other field |
| Esc | Closes the bar |

## Typing in the preview

Click anywhere in the preview's text to type there, as in a word processor. Clicking below the last line, or in an
empty document, starts a new paragraph. The toolbar and the Edit menu work there too.

| Key | Does |
| --- | --- |
| Enter | A new paragraph or item; in an empty one, ends the list or quote |
| Shift+Enter | A line break in the same paragraph |
| Tab, Shift+Tab | Moves a list item in or out |
| Backspace at the start | Turns a heading, item or quote into normal text; joins paragraphs |
| Click on the title of a note or tip | Goes into it, also when it is empty, as the arrow keys do; Backspace there removes it |
| Ctrl+click | Opens a link |
| Esc | Leaves the text, so that the arrow keys scroll |

Markdown that is typed works: `# `, `- `, `1. `, `> ` and `[ ] ` at the start of a paragraph, and `**bold**`. Anything
else is kept as the letters that were typed. HTML and front matter are changed in the editor.

Text that is copied from the preview keeps its look when it is pasted there, and is plain text for other programs.
Comments and the addresses of links that are elsewhere in the document stay when the paragraphs around them are joined.

### Tables

The bar above a table aligns a column, and has a menu to add, move and delete rows and columns, which a right click
shows as well.

| Key | Does |
| --- | --- |
| Tab, Shift+Tab | Next or previous cell; after the last one, adds a row |
| Enter | The cell below; in the last row, adds a row |
| Shift+Enter | A line break in the cell |
| Ctrl+Enter | Adds a row below |
| Alt+arrows | Moves the row or column |

### Code blocks

Type three backticks, a language if you like, and Enter. The bar above the block changes the language and copies the
code. Everything that is typed or pasted in code stays as it is. Code that is only marked by four spaces is changed in
the editor.

| Key | Does |
| --- | --- |
| Enter | A new line, indented like the one above |
| Tab, Shift+Tab | Adds or removes an indent, for all selected lines |
| Ctrl+Enter, or Down at the end | A paragraph below the block |
| Backspace in an empty block | Removes the block |
| Ctrl+A | Selects the code; pressed again, the whole document |

## Help

F1 opens the guide, `assets/help.md`, in a window of its own, where it can't be changed. When a shortcut changes, change
it there too. **Help > Check for updates** asks GitHub for the last release, only then and without sending anything about
the user. That needs a repository that everybody can see.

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

## Opening files with it

**File > Settings > Files** shows which program opens `.md`, `.markdown` and `.txt` files. Only the user can change
that, in the settings of Windows, and the button there shows the page for it. It also works for a copy that isn't
installed, if there is no other one: Windows then starts it from where it is.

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
- `src/app.rs`: main window, files and commands. `src/commands.rs`: shortcuts. `src/menu.rs`: menus. `src/menu_bar.rs`: going
  from one open menu to the next.
  `src/clipboard.rs`: copying and pasting.
- `src/toolbar.rs`: the toolbar and its styles, painted with `src/canvas.rs`. `src/gloss.rs`: the glossy menus, lists and buttons. `src/find_bar.rs`: the bar for Find and Replace; `src/app/finding.rs` has what it does.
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
- `assets/`: the program's icon. `icon.svg` is the drawing; `app.ico` has every size, with the small ones drawn
  separately so that they are sharp. `build.rs` puts it into the program.
- `vendor/`: Scintilla's source code, and the font with the icons.

Settings are kept in `%APPDATA%\Markdown Editor\settings.txt`; set `MARKDOWN_EDITOR_CONFIG` to use another folder.
`--measure-startup <report> [file]` writes the milliseconds until the editor and the preview were drawn, then closes.
