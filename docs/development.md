# Developing Stryk

Stryk is written in Rust with plain Win32, through Microsoft's `windows` crate. The editor is
[Scintilla](https://www.scintilla.org), built from source; the preview is drawn directly with Direct2D and DirectWrite.
There is no browser and no user interface framework in it.

## Build

Needs Rust and the Visual Studio C++ build tools. `rust-toolchain.toml` says which version of Rust, and `rustup` gets
that one by itself. To move to a newer one, change it there and run the tests.

```bash
cargo build --release
./target/release/stryk.exe notes.md
```

The result is a single `.exe` that also runs without being installed.

The first build also compiles Scintilla, so it takes longer than the next ones.

## Test

```bash
cargo test
```

`cargo test -- --ignored` also runs the tests that need the internet or Windows' own PDF printer, which asks for files.
The test about cancelling is for running on its own: `cargo test cancelling -- --ignored`, and then cancel.

## Things to know

- The guide behind F1 is `assets/help.md`. When a shortcut changes, change it there too.
- **Help > Check for updates** asks GitHub for the last release of this repository.
- `src/default_app.rs` and `installer/stryk.iss` tell Windows the same about the files the program opens. A test
  compares them.
- What is opened in Windows starts the program again, and that one looks for a window: `hand_over` in `src/instance.rs`.
  First it asks all windows whether they have it open. If the saved settings want a new window, an empty one is used
  before that. Otherwise it is the window that has the folder of the file, or the one used last. Programs up to version
  0.25 only ask that one, which starts a newer program for them.
- "Open with Stryk" in the right-click menu of Windows is a plain entry in the registry. The short menu of Windows 11
  only takes entries from programs with a signed package. `RightClickMenu` = `off` in `Software\Stryk` tells the next
  setup that the user has switched it off, and the setup sets it too, if the tick for the menu is taken out.
- With its ticks for `.md`, `.markdown` and `.txt` files and for source code, the setup writes the default value of
  these endings, and gives it back later. The endings of source code are those in `core/src/languages.rs`: with a new
  language, a test says what to write into `installer/stryk.iss`. `Kept` there and `KEPT` in
  `src/default_app.rs` have those that Windows runs or shows in a browser. Stryk isn't registered for them at all,
  because Windows then asks at a double click instead of running the file.
  What the user chose in Windows comes before that, and only the user can change it. In that case the last page of the
  setup offers to show the settings of Windows.
- Up to version 0.5.0 the program was called Markdown Editor. The installer's `AppId` and the file types
  `MarkdownEditor.Document` and `MarkdownEditor.Text` stay as they are, because Windows finds older copies and the
  user's chosen program by them. `read_settings` in `src/files.rs` still finds the settings from back then.
- `THIRD-PARTY.txt` has the licences of the crates that end up in the program. Update it when those change.
- `build.rs` has Windows load the libraries for printing and for the internet only when they are used, because loading
  them at the start takes time.
- `vendor/README.md` says where Scintilla, Lexilla and the icons come from, and what was changed.

## Installer and releases

Every pull request builds an installer, which you can download from the run's page on GitHub.
To release a version, set `version` in `Cargo.toml` and merge that, then push a matching tag:

```bash
git tag v1.2.3
git push origin v1.2.3
```

The installer is then attached to a new GitHub release. It installs for the current user, without
administrator rights. Its script is `installer/stryk.iss`.

## Layout

- `core/`: everything that doesn't need a window: parsing, editing rules, encodings, links, settings.
- `src/app.rs`: main window, files and commands. `src/commands.rs`: shortcuts. `src/menu.rs`: menus. `src/menu_bar.rs`: going
  from one open menu to the next.
  `src/clipboard.rs`: copying and pasting.
- `src/toolbar.rs`: the toolbar in every theme, painted with `src/canvas.rs`. `src/gloss.rs`: the glass of
  what is chosen, and the look of menus, lists and buttons. `src/find_bar.rs`: the bar for
  Find and Replace; `src/app/finding.rs` has what it does.
  `src/toolbar_buttons.rs`: the names of the buttons in the settings, and the window to choose them in. A new button
  needs a name there. `src/app/toolbar_menu.rs`: the menu after a right click on the toolbar.
  `src/icons.rs`: the icons. `src/table_grid.rs`: the squares for the size of a new table.
- Themes, such as glossy and matte, are `Design` in `core/src/settings.rs`. A new one also needs its entry in `DESIGNS`
  of `src/settings_window.rs`, which the menu, the settings and the tour show, an icon for its command, and its colours
  in `src/toolbar.rs`, `src/app/tab_bar.rs` and `src/gloss.rs`.
- Tabs: `src/app/tabs.rs` keeps the documents that aren't in use, and `src/app/tab_bar.rs` has the row, with the rules for
  both in `core/src/tabs.rs`. `src/unsaved.rs` asks about several unsaved files. When the last
  window closes, unsaved texts go to the folder `unsaved` beside the settings instead, in the form that
  `core/src/unsaved.rs` has. `src/instance.rs` hands files over to a
  window that is open; windows with different settings folders (`STRYK_CONFIG`) don't know each other.
- The explorer: `src/app/explorer.rs` has the panel, `src/app/explorer/reading.rs` what it knows of the drive,
  `src/app/explorer/changing.rs` new, renamed and deleted files, and `src/app/explorer/finder.rs` the search. The rules
  are in `core/src/explorer.rs` and `core/src/file_search.rs`. `src/folder_box.rs` asks where a folder should open.
  `src/folder.rs` reads, searches and watches folders on
  threads of their own, and `src/file_work.rs` changes files.
  `src/app/start_page.rs`: the hints while no file is open. `src/row_list.rs`: a list with drawn rows, for the explorer
  and the panel below the text. `src/motion.rs` lets the rows of a folder slide open and closed.
- `src/app/sliding.rs`: the explorer and the panel slide in and out. While they do, the text keeps its size and only
  moves, as wrapping the lines of a long text for each frame would take too long.
- The panel below the text: `src/app/panel.rs` has the panel, which can get other pages later, and
  `src/app/searching.rs` its page for the search in all files. `src/hunt.rs` reads the files on threads of its own, and
  `core/src/folder_search.rs` finds the lines and has the list of them, with their ticks.
  `src/app/replacing.rs` replaces what is ticked: in tabs itself, and in other files with the threads of
  `src/file_changes.rs`. `core/src/replace.rs` changes a text and knows how to take that back.
  `core/src/ignore.rs` has the rules of `.gitignore` files.
- `src/default_app.rs`: what Windows has to know to open files with the program.
- Changes since the last commit: `src/git.rs` asks the Git that is installed, and `core/src/git.rs` reads its answers.
  It does that only for folders that somebody said yes to, as a repository can make Git start programs or open files on
  other computers. `check` refuses the settings known for that as well. `core/src/changes.rs` compares the lines,
  `src/app/changes.rs` has the marks and the branch, `src/app/review.rs` the page of the panel with all files that
  changed, and `src/change_view.rs` the window with the old lines. `src/app/blocked.rs` has what happens when files are
  in the way of another branch. `src/git/branches.rs` remembers the branches, as starting Git takes long.
  `src/git/renames.rs` tells Git about a new name that somebody gives in the explorer. Nobody asked for Git there, so it
  starts no filters and hooks, also not those in the settings. Git can't commit a name with only other capitals with
  `--only`, so `work` in `src/git.rs` then commits all that is ready, and refuses if that has files without a tick.
- Putting changes aside (Git calls that a stash): `src/git/aside.rs` does it, and `src/app/aside.rs` is its page in the
  panel. Git frees its index several times while it does that, so `stash` takes the lock itself for the whole time and
  gives Git a copy. Before it brings something back, it looks for everything that could be in the way, as Git itself can
  stop in the middle. So there are never marks of a conflict in a file.
- `src/message.rs`: a message or a question in the look of the program, perhaps with files that can be clicked. What is
  about Git uses it; `App::ask` still shows the plain box of Windows.
- Suggestions: `core/src/completion.rs` finds the words, `core/src/web.rs` has those of HTML and CSS and where they go,
  `src/app/completing.rs` says when, and `src/suggestions.rs` is
  the small list. It never takes the keyboard from the text. `src/tab_words.rs` collects the words of other tabs on a
  thread, when they are needed for the first time after a tab was left.
- `src/ui_font.rs`: the font of menus and buttons, and which installed fonts fit there.
- The light bulb: `src/app/hints.rs` says where it appears and what its menu offers, and `src/bulb.rs` is the small
  window with it. `core/src/bulb.rs` finds a corner of the selected text where no other text is, counts what is selected
  and finds web addresses.
- Plain text: `core/src/lines.rs` changes lines, and `src/app/plain_text.rs` has the mode, the tools and the status bar.
  `src/go_to.rs`: the small window that asks for a line, and lists the headings or the functions and classes.
  `core/src/outline.rs` finds those, with a few rules for each language that look at one line after the other.
  `core/src/quotes.rs` finds the text in the quotes around the caret. `core/src/history.rs` finds the text that a tab
  began with, from the undo history, for Revert.
- Source code: `core/src/languages.rs` has the languages, how to tell them from a file, and what the style numbers of
  Lexilla mean. `src/code_colours.rs` gives Scintilla the module and the colours, and `src/lexers.cxx` finds a module.
- The minimap: `src/app/minimap.rs`, with where things are and lead in `core/src/minimap.rs`
- Marks beside the text: `Marks` in `src/scroll_bar.rs`, for the scroll bar and the minimap. They are for what was
  found, and can be for anything else that has places in the text.
- Editing code: `src/app/source.rs`, with the rules in `core/src/comments.rs` and `core/src/indent.rs`
- Fonts for other languages: `core/src/scripts.rs` knows which letters belong to which, and `src/script_fonts.rs` gives
  them their fonts in the editor, the preview and on paper.
- Printing: `core/src/pages.rs` divides a document into pages, `src/viewer/print.rs` draws them, and `src/printing.rs`
  sends them to the printer.
- `src/about.rs`: the window about the program. `src/updates.rs` and `core/src/update.rs`: looking for a newer version.
  `src/welcome.rs`: the tour on the first start, which `tour_waits` in the settings is about.
- `src/dialog.rs`: windows and controls in the program's own look, used by `src/link_box.rs` and
  `src/settings_window.rs`. `src/picker.rs`: lists that open, with or without a search.
  `src/scroll_bar.rs`: the thin scroll bars of the editor, the preview and tables.
- `src/viewer.rs`: the preview. `src/sci.rs`: the connection to Scintilla.
- Typing in the preview: `core/src/typing.rs` has the rules within a text, `core/src/flow.rs` those between paragraphs,
  `core/src/cells.rs` and `core/src/table.rs` those of tables, and `core/src/listing.rs` those of code.
  `src/viewer/editing.rs` has the caret and `src/viewer/bar.rs` the bar. The keys and commands are in
  `src/app/preview_editing.rs`, `src/app/table_editing.rs` and `src/app/code_editing.rs`.
- `assets/`: the guide, and the program's icon. `app.ico` has every size, and `build.rs` puts it into the program.
  `logo.png` is the largest one, for the README. `gravitide.png` is the logo in the window about Stryk, which also
  names the libraries and their versions: a test says when those there are old.
- `vendor/`: the source code of Scintilla and Lexilla, and the font with the icons.

Settings are kept in `%APPDATA%\Stryk\settings.txt`; set `STRYK_CONFIG` to use another folder.
`--measure-startup <report> [file]` writes the milliseconds until the editor and the preview were drawn, then closes.
