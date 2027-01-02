<p align="center">
  <img src="assets/logo.png" width="112" alt="The Stryk logo: a slanted S of glass">
</p>

<h1 align="center">Stryk</h1>

<p align="center">
  <strong>Instant editing. Zero friction.</strong><br>
  A fast, native editor for markdown, text and source code on Windows.
</p>

<p align="center">
  <a href="https://github.com/srisar/stryk/releases/latest"><img src="https://img.shields.io/github/v/release/srisar/stryk?label=download" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/srisar/stryk" alt="MIT license"></a>
</p>

Stryk is a free, open-source editor for markdown, plain text and source code. Write markdown on one side, or type straight
into the preview on the other. It is a single native program of about 4 MB, without a browser inside, so it opens
quickly and stays light. It works offline, and your documents never leave your computer.

Up to version 0.5.0 it was called Markdown Editor. Updating keeps your settings and the files that open with it.

<p align="center">
  <img src="docs/images/editor-and-preview.png" width="820" alt="Four files in tabs. The one in front is about the night sky: the markdown on the left, and on the right how it looks, with a tip, a table, a task list and coloured code">
</p>

## Features

- **Type in the preview:** click in the text and write, as in a word processor. Tables, lists, quotes and code blocks can be changed there too, and the markdown stays tidy.
- **Tabs:** keep many files open in one window. A double click in Windows opens a file there too, and Stryk starts with the files from last time, where you were in them, and with the text you hadn't saved.
- **A file explorer:** drop a folder on the window and its files are beside the text. Find one by a few letters of its name, and make, rename and delete files and folders without leaving Stryk.
- **Three views:** editor, preview, or both side by side, which scroll together.
- **Everything has a button:** headings, lists, tables, links, pictures, notes and tips, code blocks and footnotes. And a shortcut, if you prefer the keyboard.
- **Go to a heading or a function** by typing a few letters of its name, in markdown and in code.
- **What changed since the last commit:** marks beside the lines, in the explorer and in the minimap. One click shows the old lines and brings them back. A page lists all changed files with the old and the new text side by side, to commit them or go to another branch. It uses the Git on your computer.
- **Tools that fit the file:** the toolbar has formatting for markdown, sorting and tidying lines for plain text, and comments and folding for code. A right click on the toolbar can hide that row, or any button that you don't need.
- **Tables without counting pipes:** pick a size, then add, move, align and delete rows and columns with the mouse or the keys.
- **Code in colour:** for more than 20 languages, with a button to copy it.
- **Find and replace** in a bar below the toolbar, with all matches marked in the text, the minimap and the scroll bar.
- **Search in all files** of the folder, in a panel below the text that lists the lines while you type. Replace what you tick, see each line before it changes, and take it all back with one click.
- **Source code too:** about 50 languages with colours, from Python and JavaScript to C++ and SQL, also in files of many megabytes. With matching brackets, folding, words that are suggested as you type, a light bulb with what can be done with the selected text, comments by shortcut and indentation that follows the file.
- **A minimap:** a small picture of the text next to the scroll bar or in place of it, to see where you are and go anywhere with one click.
- **A plain text editor as well:** `.txt` and other files open as they are, without markdown. Sort lines, change the case, go to a line, see spaces, and change the encoding or the line endings.
- **A font for each language:** choose one font for Tamil, another for Hindi or Japanese, and keep your favourite for English, all in the same document.
- **Print** a document as the preview shows it, on paper or as a PDF file.
- **Pictures by pasting or dropping:** they are kept next to your document, so both can move together.
- **GitHub's markdown:** tables, task lists, footnotes, alerts such as `> [!TIP]`, and emoji names. Highlight, subscript and superscript can be turned on.
- **Light and dark**, following Windows if you like, with two styles for the toolbar, eight colours and your own fonts.
- **Careful with your files:** it keeps the encoding and the line endings, and saves your text if it ever crashes.

<table>
  <tr>
    <td width="50%"><img src="docs/images/preview.png" alt="The light theme with only the preview, which looks like a page. The caret is in the text of a tip, and the toolbar works there too"></td>
    <td width="50%"><img src="docs/images/find-and-groups.png" alt="The toolbar with labelled groups, and the bar for find and replace with matches marked in the text"></td>
  </tr>
</table>

<p align="center">
  <img src="docs/images/source-code.png" width="820" alt="Source code in Rust with colours, marked brackets, folding in the margin and the minimap on the right">
</p>

<p align="center">
  <img src="docs/images/explorer.png" width="820" alt="The explorer on the left with the files and folders of a project, and beside it a Python file in one of three tabs">
</p>

## Install

Needs Windows 10 (version 1703 or later) or Windows 11, 64-bit.

1. Download `stryk-<version>-setup.exe` from the [latest release](https://github.com/srisar/stryk/releases/latest).
2. Run it. The setup isn't signed yet, so Windows SmartScreen may warn the first time. Choose **More info > Run anyway**.

It installs for you only, so it needs no administrator rights. To update, run a newer setup; your settings stay. To
remove it, use **Settings > Apps** in Windows.

To open `.md` and `.txt` files or source code with a double click, tick that in the setup. Files that Windows runs or shows in a browser, such as `.bat`, `.py` and `.html`, keep their program. Later, go to **File > Settings > Windows** and choose it there.

Any other file, or a folder, opens with a right click and **Open with Stryk**. In Windows 11 that is below **Show more options**, or use Shift and a right click. A tick in the setup, or the same page of the settings, takes it out of the menu.

A folder opens in a window of its own. A file opens in the window that has its folder, or else in the one you used last. **File > Settings > Files** can change both.

## Using it

Press **F1** in the program for the [whole guide](assets/help.md). These shortcuts are a good start:

| To | Press |
| --- | --- |
| Make a heading | Ctrl+1 to Ctrl+6 |
| **Bold**, *italic*, `code` | Ctrl+B, Ctrl+I, Ctrl+E |
| Add a link or a picture | Ctrl+K, Ctrl+Shift+I |
| Start a bulleted, numbered or task list | Ctrl+Shift+8, Ctrl+Shift+7, Ctrl+Shift+T |
| Open a menu with everything to insert | Alt+I |
| Find, or find and replace | Ctrl+F, Ctrl+H |
| Show the editor, both, or the preview | Ctrl+Shift+1, 2 or 3 |
| Open a folder, or find a file in it | Ctrl+Shift+O, Ctrl+Shift+P |
| Search in all files of the folder, or replace there | Ctrl+Shift+F, Ctrl+Shift+H |
| Go to the next tab, or close one | Ctrl+Tab, Ctrl+W |

Markdown that you type in the preview works as well: `# `, `- `, `1. `, `> ` or three backticks at the start of a
paragraph.

## Privacy

There is no account, no advertising and no tracking. The program goes online only when you choose **Help > Check for
updates**, which asks GitHub for the number of the newest version. Links open in your browser, and only when you click
them. Pictures on the web aren't loaded.

Settings are in `%APPDATA%\Stryk`.

## Build it yourself

You need [Rust](https://rustup.rs) and the C++ build tools of Visual Studio.

```powershell
git clone https://github.com/srisar/stryk
cd stryk
cargo run --release
```

[docs/development.md](docs/development.md) explains how the code is organised, how to test it and how releases are made.
Found a bug or missing something? [Open an issue](https://github.com/srisar/stryk/issues).

## Credits

- **Editor:** [Scintilla](https://www.scintilla.org) and, for the colours of source code, [Lexilla](https://www.scintilla.org/Lexilla.html), both by Neil Hodgson, under [their own licence](vendor/lexilla/License.txt).
- **Icons:** [Tabler Icons](https://tabler.io/icons) by Paweł Kuna (MIT).
- **Reading markdown:** [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark) (MIT). This and the other crates are listed in [THIRD-PARTY.txt](THIRD-PARTY.txt).

## License

Stryk is free and open source under the [MIT License](LICENSE). The parts above keep their own licences. The
Gravitide name belongs to Gravitide and is not covered by the MIT License.

<p align="center">Built by <a href="https://gravitide.dev">Gravitide</a> from Sri Lanka with Love ❤️</p>
