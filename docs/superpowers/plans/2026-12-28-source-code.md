# Source code with colours: plan

**Goal:** source files open with the colours of their language, which the status bar shows and can change.

**Architecture:** the table of languages is in `core`; Lexilla colours inside Scintilla; the app only decides which language.

**Spec:** `docs/superpowers/specs/2026-12-28-source-code-design.md`

## Constraints

- Lexilla 5.6.0 stays unchanged. Lines up to 120 characters, no `cargo fmt`.
- No new crates. Starting must not get slower, and the program at most 0.7 MB bigger.
- Markdown, the preview and its code blocks don't change.

## Review focus

- `Makefile` saved as itself must not become `Makefile.txt`.
- Going from code to markdown and back leaves no colours of the other one.
- Changing the theme or font while code is open keeps its colours.
- An unknown name with a BOM or `\r\n` in the first line still gets its language.
- A language chosen by hand stays when the file is saved or read again.

## Tasks

### 1. Table of languages

`core/src/languages.rs`, `core/tests/languages.rs`.

- [ ] `pub struct Language { name, lexer, ends, names, programs, words, options, tabs }`, all `&'static`
- [ ] `pub static LANGUAGES: &[Language]`, sorted by name; `named(&str) -> Option<&'static Language>`
- [ ] `pub enum Kind { Markdown, Plain, Code(&'static Language) }` and `kind_of(path: &Path, text: &str) -> Kind`
- [ ] `pub enum Look { Text, Keyword, Type, Name, Str, Number, Comment, Special, Bad }` and `look(lexer, style: u8) -> Look`
- [ ] Tests: endings in any case, whole names, first lines (`#!/usr/bin/env python3`, `<?xml`, `<!DOCTYPE html>`), `.txt`
  with `#!` is plain, no ending is claimed twice, search words

### 2. Lexilla in the program

`vendor/lexilla/`, `vendor/README.md`, `build.rs`, `src/lexers.cxx`, `src/sci.rs`, `src/theme.rs`.

- [ ] Copy only the modules that are used, `lexlib`, `include`, the licence and the version
- [ ] `Sci::set_language(Option<&'static Language>)`; colours for `Look` in `set_look`
- [ ] Tests with a real Scintilla window: a sample of each language, the 13 hard samples, back to markdown, every lexer in
  the table exists; contrast of every colour at least 4.5 in both themes

### 3. Documents that are code

`src/app.rs`, `src/app/plain_text.rs`, `src/commands.rs`.

- [ ] `set_plain(bool)` becomes `set_kind(Kind)`; opening, reading again and saving under a new name use `kind_of`
- [ ] The list of languages for the status bar and View > Language, with `picker::pick`
- [ ] File dialogs: source code in the filters, endings for new files
- [ ] Files over 50 MB open as plain text
- [ ] Window tests: open, change, theme, save as, read again, status bar

### 4. Finish

- [ ] Help, README, `docs/development.md`
- [ ] Measure start-up, size, and a 10 MB file: opening, going to the end, typing in the middle
