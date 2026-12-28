# Source code with colours

Status: approved on 2026-12-28.

## Why

Version 1 is to be a fast editor for practically any text file, source code too, without becoming an IDE. Source code
opens as plain text now, all in one colour.

## What it does

- **Languages.** About 45, among them C, C++, C#, Java, JavaScript, TypeScript, Python, PHP, HTML, CSS, JSON, SQL, Rust,
  Go, shell and PowerShell.
- **Finding the language.** By the end of the file name, by whole names such as `Makefile`, and for unknown names by the
  first line, such as `#!/bin/bash`. Anything else is plain text, as before. `.txt` and `.log` always are.
- **Changing it.** The status bar names the language. A click opens a list with a search box, like that for fonts, with
  Markdown and Plain text at the top. View > Language opens the same list.
- **Colours.** One small set for all languages, in light and dark: keyword, string, number and comment, as in code blocks
  of the preview, and new ones for names, types and special lines such as `#include`.
- **Big files.** Only what has been shown gets colours. Files over 50 MB open as plain text; a language can still be
  chosen.
- **Saving.** A new name can change the language. Save as offers the right file ending and never adds `.txt` to
  a name such as `Makefile`.
- **Tabs.** Makefiles and Go use tabs, also in a new file.

Source code is otherwise treated as plain text: one toolbar row, no preview, and the tools for lines. Markdown, the
preview and its code blocks stay as they are.

Not in this step: matching brackets, commenting lines, folding, completion, tabs for files and the file explorer. Finding
the language of a file stays apart from the menus, so that the explorer can use it.

## Approaches

1. **Lexilla for source files** (chosen). It is made for Scintilla, goes on from the line that was changed, and got none
   of 13 hard samples clearly wrong. About 180 ms for 10 MB. Adds about 0.55 MB with the chosen modules.
2. Extending our own colouring. It got 8 of the 13 wrong, always starts at the top, and every language would have to be
   written and kept up by hand. It stays for code blocks in the preview.
3. Tree-sitter. Understands code better, but is known for much more size per language. Not measured.

Known gaps, all of them in Lexilla's modules:

- CSS inside HTML has no colours, and the last letter of a comment at the very end of a shell script has none.
- These end a string or comment too early or too late: `'''` in Groovy, `@$"\"` in C#, a comment inside of another in
  Kotlin, `\'` in SQL, a quote or `//` in the text of JSX, and `#[[` over several lines in CMake.
- Batch and Perl files with a line over 20,000 bytes open without colours, since those modules get very slow then.

## How

- `vendor/lexilla/`: Lexilla 5.6.0, unchanged, with only the modules that are used. `src/lexers.cxx` finds one by name.
- `core/src/languages.rs`: the table of languages (names, file endings, first lines, keywords, options) and what each style
  number of a module means. No Windows code, so it has plain tests.
- `src/sci.rs`: gives Scintilla the module, the keywords and the colours.
- `src/app/plain_text.rs`: a document is markdown, plain text, or code in a language.
