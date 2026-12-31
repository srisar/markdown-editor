//! Colours for source code in the editor. Lexilla finds the pieces, inside of Scintilla.
use std::ffi::{CString, c_char, c_void};
use std::path::Path;

use mdcore::changes::Change;
use mdcore::folds;
use mdcore::languages::{Kind, Language, Look, kind_of, look};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, HWND_MESSAGE};

use crate::icons;
use crate::sci::*;
use crate::theme::{DARK, Theme, bgr};

unsafe extern "C" {
    /// In `lexers.cxx`. Null if there is no module with that name.
    fn create_lexer(name: *const c_char) -> *mut c_void;
    /// Added to Scintilla for this program, see `vendor/README.md`.
    fn Scintilla_SetFoldEndHook(hook: extern "C" fn(*const u8, usize, *const u8, usize, *mut usize) -> usize);
}

/// Says which part of the last line of a folded block is shown: where it starts, and its length.
extern "C" fn fold_end(
    header: *const u8, header_len: usize, last: *const u8, last_len: usize, start: *mut usize,
) -> usize {
    // Scintilla cuts long lines, maybe within a character.
    let text = |start: *const u8, len: usize| {
        let bytes = unsafe { std::slice::from_raw_parts(start, len) };
        match std::str::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => std::str::from_utf8(&bytes[..error.valid_up_to()]).unwrap_or_default(),
        }
    };
    let part = folds::end(text(header, header_len), text(last, last_len));
    unsafe { *start = part.start };
    part.len()
}

/// Scintilla has uses of its own for these styles.
const RESERVED: std::ops::RangeInclusive<usize> = 32..=39;
pub const FOLD_MARGIN: usize = 2;
/// Between the numbers of the lines and the arrows, the marks for what changed: lines that are other or new, and
/// deleted ones above a line or below the last one.
pub const CHANGES: usize = 1;
const CHANGE_MARKS: [u32; 4] = [1, 2, 3, 4];
/// The indicators for brackets. The one below them is for what was found, as are some above them, see `sci`.
const PARTNERS: usize = INDICATOR_CONTAINER as usize + 1;
const ALONE: usize = PARTNERS + 1;
/// Every module takes these, and leaves alone what it doesn't know.
const FOLDING: &[(&str, &str)] = &[
    ("fold", "1"),
    ("fold.at.else", "1"),
    // Empty lines after a block don't belong to it.
    ("fold.compact", "0"),
    ("fold.comment", "1"),
    ("fold.html", "1"),
    ("fold.preprocessor", "1"),
    ("lexer.rust.fold.at.else", "1"),
];
/// A longer text beside the editor has no colours, in bytes.
const MOST_BESIDE: usize = 4 << 20;
/// The highest style that a module uses.
const LAST: usize = 127;

impl Sci {
    /// Shows the text as markdown, as plain text or as code in a language.
    pub fn set_kind(&self, kind: Kind, theme: &Theme) {
        self.unfold_all();
        self.kind.set(kind);
        self.send(SCI_CLEARDOCUMENTSTYLE, 0, 0);
        if self.send(SCI_GETMAXLINESTATE, 0, 0) > 0 {
            // What one kind of colouring keeps for each line means nothing to another.
            for line in 0..self.send(SCI_GETLINECOUNT, 0, 0) as usize {
                self.send(SCI_SETLINESTATE, line, 0);
            }
        }
        let is_code = match kind {
            Kind::Code(language) => self.set_lexer(language),
            _ => false,
        };
        if !is_code {
            self.send(SCI_SETILEXER, 0, 0);
        }
        self.look_like(kind, theme);
        // It all gets its colours again when it is drawn.
        self.send(SCI_STARTSTYLING, 0, 0);
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    /// Gets ready for a document that has its styles for `kind` already.
    pub fn look_like(&self, kind: Kind, theme: &Theme) {
        self.kind.set(kind);
        // A jump to the end of a long file shows it at once, and its colours as soon as they are there.
        let is_code = matches!(kind, Kind::Code(_));
        let idle = if is_code { SC_IDLESTYLING_TOVISIBLE } else { SC_IDLESTYLING_NONE };
        self.send(SCI_SETIDLESTYLING, idle as usize, 0);
        self.set_colours(theme);
    }

    /// The first lines of the blocks that are folded.
    pub fn folded(&self) -> Vec<usize> {
        let next = |line: usize| usize::try_from(self.send(SCI_CONTRACTEDFOLDNEXT, line, 0)).ok();
        std::iter::successors(next(0), |line| next(line + 1)).collect()
    }

    /// Folds what `folded` gave.
    pub fn fold_again(&self, folded: &[usize]) {
        // Those inside of others come first.
        for line in folded.iter().rev() {
            self.send(SCI_FOLDLINE, *line, SC_FOLDACTION_CONTRACT as isize);
        }
    }

    fn set_lexer(&self, language: &Language) -> bool {
        let Ok(name) = CString::new(language.lexer) else { return false };
        let lexer = unsafe { create_lexer(name.as_ptr()) };
        if lexer.is_null() {
            return false;
        }
        // From here on, it belongs to Scintilla.
        self.send(SCI_SETILEXER, 0, lexer as isize);
        for (name, value) in FOLDING.iter().chain(language.options) {
            let (name, value) = (format!("{name}\0"), format!("{value}\0"));
            self.send(SCI_SETPROPERTY, name.as_ptr() as usize, value.as_ptr() as isize);
        }
        for (list, words) in language.words {
            self.send_str(SCI_SETKEYWORDS, *list, words);
        }
        true
    }

    /// The margin with the arrows for folding, and the boxes around brackets.
    pub fn configure_code(&self) {
        self.send(SCI_SETMARGINTYPEN, CHANGES, SC_MARGIN_SYMBOL as isize);
        let mask: u32 = CHANGE_MARKS.iter().map(|mark| 1 << mark).sum();
        self.send(SCI_SETMARGINMASKN, CHANGES, mask as isize);
        self.send(SCI_SETMARGINSENSITIVEN, CHANGES, 1);
        self.send(SCI_SETMARGINCURSORN, CHANGES, SC_CURSORARROW as isize);
        self.send(SCI_SETMARGINTYPEN, FOLD_MARGIN, SC_MARGIN_SYMBOL as isize);
        self.send(SCI_SETMARGINMASKN, FOLD_MARGIN, SC_MASK_FOLDERS as i32 as isize);
        self.send(SCI_SETMARGINSENSITIVEN, FOLD_MARGIN, 1);
        self.send(SCI_SETMARGINCURSORN, FOLD_MARGIN, SC_CURSORARROW as isize);
        // The others are arrows, see `set_code_marks`.
        for marker in SC_MARKNUM_FOLDEREND..=SC_MARKNUM_FOLDEROPEN {
            self.send(SCI_MARKERDEFINE, marker as usize, SC_MARK_EMPTY as isize);
        }
        let by_itself = SC_AUTOMATICFOLD_SHOW | SC_AUTOMATICFOLD_CHANGE;
        self.send(SCI_SETAUTOMATICFOLD, by_itself as usize, 0);
        self.send(SCI_FOLDDISPLAYTEXTSETSTYLE, SC_FOLDDISPLAYTEXT_BOXED as usize, 0);
        // Any text will do: Scintilla was changed to draw a mark instead.
        self.send_str(SCI_SETDEFAULTFOLDDISPLAYTEXT, 0, "…");
        unsafe { Scintilla_SetFoldEndHook(fold_end) };
        for mark in [PARTNERS, ALONE] {
            self.send(SCI_INDICSETSTYLE, mark, INDIC_STRAIGHTBOX as isize);
            self.send(SCI_INDICSETUNDER, mark, 1);
            self.send(SCI_INDICSETALPHA, mark, 60);
            self.send(SCI_INDICSETOUTLINEALPHA, mark, 200);
        }
        self.send(SCI_BRACEHIGHLIGHTINDICATOR, 1, PARTNERS as isize);
        self.send(SCI_BRACEBADLIGHTINDICATOR, 1, ALONE as isize);
    }

    /// The colours of what `configure_code` sets up.
    pub fn set_code_marks(&self, theme: &Theme) {
        self.send(SCI_SETFOLDMARGINCOLOUR, 1, bgr(theme.editor));
        self.send(SCI_SETFOLDMARGINHICOLOUR, 1, bgr(theme.editor));
        // The same arrows as in the explorer.
        let size = icons::SMALL * unsafe { GetDpiForWindow(self.hwnd) } as i32 / 96;
        self.send(SCI_RGBAIMAGESETWIDTH, size as usize, 0);
        self.send(SCI_RGBAIMAGESETHEIGHT, size as usize, 0);
        for (icon, markers) in [
            (icons::RIGHT, [SC_MARKNUM_FOLDER, SC_MARKNUM_FOLDEREND]),
            (icons::DOWN, [SC_MARKNUM_FOLDEROPEN, SC_MARKNUM_FOLDEROPENMID]),
        ] {
            let image = icons::image(icon, size, theme.muted);
            for marker in markers {
                self.send(SCI_MARKERDEFINERGBAIMAGE, marker as usize, image.as_ptr() as isize);
            }
        }
        self.send(SCI_STYLESETFORE, STYLE_FOLDDISPLAYTEXT as usize, bgr(theme.faint));
        self.send(SCI_INDICSETFORE, PARTNERS, bgr(theme.accent));
        self.send(SCI_INDICSETFORE, ALONE, bgr(theme.bad));
    }

    /// The marks for what changed, for lines of this height.
    pub fn set_change_look(&self, theme: &Theme, width: i32) {
        for (mark, colour) in CHANGE_MARKS.into_iter().zip(&theme.changes[..2]) {
            self.send(SCI_MARKERDEFINE, mark as usize, SC_MARK_BAR as isize);
            self.send(SCI_MARKERSETFORE, mark as usize, bgr(*colour));
            self.send(SCI_MARKERSETBACK, mark as usize, bgr(*colour));
        }
        for mark in CHANGE_MARKS {
            // Without a margin for them, Scintilla would paint whole lines in their colour.
            self.send(SCI_MARKERSETALPHA, mark as usize, SC_ALPHA_TRANSPARENT as isize);
        }
        let height = self.send(SCI_TEXTHEIGHT, 0, 0) as i32;
        self.send(SCI_RGBAIMAGESETWIDTH, width as usize, 0);
        self.send(SCI_RGBAIMAGESETHEIGHT, height as usize, 0);
        let colour = theme.changes[2];
        let thick = (width / 4).max(2);
        for (mark, top) in CHANGE_MARKS[2..].iter().zip([0, height - thick]) {
            let shown = |y: i32| if (top..top + thick).contains(&y) { 255 } else { 0 };
            let pixel = |y: i32| [(colour >> 16) as u8, (colour >> 8) as u8, colour as u8, shown(y)];
            let image: Vec<u8> = (0..height).flat_map(|y| (0..width).flat_map(move |_| pixel(y))).collect();
            self.send(SCI_MARKERDEFINERGBAIMAGE, *mark as usize, image.as_ptr() as isize);
        }
    }

    /// Whether some line has a mark for a change.
    pub fn has_change_marks(&self) -> bool {
        let mask: u32 = CHANGE_MARKS.iter().map(|mark| 1 << mark).sum();
        self.send(SCI_MARKERNEXT, 0, mask as isize) >= 0
    }

    /// Marks these changes, and no others.
    pub fn mark_changes(&self, changes: &[Change]) {
        for mark in CHANGE_MARKS {
            self.send(SCI_MARKERDELETEALL, mark as usize, 0);
        }
        let last = self.send(SCI_GETLINECOUNT, 0, 0) as usize - 1;
        let [other, new, above, below] = CHANGE_MARKS;
        for change in changes {
            if change.new.is_empty() {
                let mark = if change.new.start > last { below } else { above };
                self.send(SCI_MARKERADD, change.new.start.min(last), mark as isize);
                continue;
            }
            let mark = if change.old.is_empty() { new } else { other };
            for line in change.new.clone() {
                self.send(SCI_MARKERADD, line, mark as isize);
            }
        }
    }

    /// Hides the lines of the block that starts at `line`.
    pub fn fold(&self, line: usize) {
        self.keep_last_line(self.send(SCI_GETLASTCHILD, line, -1) as usize);
        self.send(SCI_FOLDLINE, line, SC_FOLDACTION_CONTRACT as isize);
    }

    /// Folds all blocks, also those inside of others.
    pub fn fold_all(&self) {
        self.colour_to(self.len());
        self.keep_last_line(self.send(SCI_GETLINECOUNT, 0, 0) as usize - 1);
        self.send(SCI_FOLDALL, (SC_FOLDACTION_CONTRACT | SC_FOLDACTION_CONTRACT_EVERY_LEVEL) as usize, 0);
    }

    /// Some modules make the empty line at the end part of the block above it. It is where one goes on writing.
    fn keep_last_line(&self, line: usize) {
        if line + 1 == self.send(SCI_GETLINECOUNT, 0, 0) as usize && self.line_range(line).is_empty() {
            let level = self.send(SCI_GETFOLDLEVEL, line, 0) as u32 & !SC_FOLDLEVELWHITEFLAG;
            self.send(SCI_SETFOLDLEVEL, line, level as isize);
        }
    }

    /// Shows everything that is folded.
    pub fn unfold_all(&self) {
        if self.send(SCI_CONTRACTEDFOLDNEXT, 0, 0) >= 0 {
            self.send(SCI_FOLDALL, SC_FOLDACTION_EXPAND as usize, 0);
        }
    }

    /// Makes sure that the text has its styles up to a place. They may still wait for the next drawing.
    pub fn colour_to(&self, end: usize) {
        let end = end.min(self.len());
        let start = self.send(SCI_GETENDSTYLED, 0, 0) as usize;
        if start < end {
            self.send(SCI_COLOURISE, self.line_range(self.line_at(start)).start, end as isize);
        }
    }

    /// What code looks like at a place.
    pub fn look_at(&self, place: usize) -> Look {
        let Kind::Code(language) = self.kind.get() else { return Look::Text };
        self.colour_to(place + 1);
        look(language.lexer, self.send(SCI_GETSTYLEINDEXAT, place, 0) as u8)
    }

    /// Whether a place is in text or a comment, where brackets and colons have no meaning.
    pub fn is_quoted(&self, place: usize) -> bool {
        matches!(self.look_at(place), Look::Str | Look::Comment)
    }

    /// The bracket beside the caret, first of all the one before it, and its partner if it has one. Brackets in text
    /// only don't count where it has its colours, so more of it gets them, at most `most` bytes. `None` if that isn't
    /// enough to tell.
    pub fn bracket_at(&self, caret: usize, most: usize) -> Option<(usize, Option<usize>)> {
        let is_bracket = |place: &usize| {
            let c = self.send(SCI_GETCHARAT, *place, 0) as u8;
            b"()[]{}".contains(&c) && !self.is_quoted(*place)
        };
        let place = caret.checked_sub(1).into_iter().chain([caret]).find(is_bracket)?;
        let limit = (self.send(SCI_GETENDSTYLED, 0, 0) as usize).saturating_add(most);
        loop {
            let partner = usize::try_from(self.send(SCI_BRACEMATCH, place, 0)).ok();
            let needed = partner.map_or(self.len(), |partner| partner + 1);
            let coloured = self.send(SCI_GETENDSTYLED, 0, 0) as usize;
            if needed > coloured && needed > limit {
                return None;
            }
            self.colour_to(needed);
            if self.send(SCI_GETENDSTYLED, 0, 0) as usize <= coloured {
                return Some((place, partner));
            }
        }
    }

    /// The colours for code, or none for plain text.
    pub fn set_code_colours(&self, theme: &Theme) {
        let lexer = match self.kind.get() {
            Kind::Code(language) => language.lexer,
            _ => "",
        };
        for style in (0..=LAST).filter(|style| !RESERVED.contains(style)) {
            self.send(SCI_STYLESETFORE, style, bgr(colour(theme, look(lexer, style as u8))));
            self.send(SCI_STYLESETBOLD, style, 0);
            self.send(SCI_STYLESETITALIC, style, 0);
        }
    }
}

fn colour(theme: &Theme, look: Look) -> u32 {
    match look {
        Look::Text => theme.text,
        Look::Keyword => theme.keyword,
        Look::Type => theme.types,
        Look::Name => theme.names,
        Look::Str => theme.string,
        Look::Number => theme.number,
        Look::Comment => theme.comment,
        Look::Special => theme.special,
        Look::Bad => theme.bad,
    }
}

/// The styles of a text, one for each byte, as the editor would give them to a file with this name. For a text beside the
/// editor, on any thread. `None` if it has no colours.
pub fn styles_of(path: &Path, text: &str) -> Option<(Kind, Vec<u8>)> {
    let kind = kind_of(path, text);
    if kind == Kind::Plain || text.is_empty() || text.len() > MOST_BESIDE {
        return None;
    }
    let sci = Sci::new(HWND_MESSAGE, unsafe { GetModuleHandleW(None) }.ok()?.into()).ok()?;
    sci.load(text);
    // The colours themselves come later, as the theme can change.
    sci.set_kind(kind, &DARK);
    if kind == Kind::Markdown { sci.style_to(sci.len()) } else { sci.colour_to(sci.len()) }
    let is_whole = sci.len() == text.len();
    let styles = (0..text.len()).map(|at| sci.send(SCI_GETSTYLEINDEXAT, at, 0) as u8).collect();
    unsafe {
        let _ = DestroyWindow(sci.hwnd);
    }
    is_whole.then_some((kind, styles))
}

/// The colour of one of these styles.
pub fn colour_of(theme: &Theme, kind: Kind, style: u8) -> u32 {
    match kind {
        Kind::Code(language) => colour(theme, look(language.lexer, style)),
        _ => {
            let looks = markdown_looks(theme);
            looks.iter().find(|(tok, ..)| *tok as u8 == style).map_or(theme.text, |(_, colour, ..)| *colour)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::LIGHT;
    use mdcore::comments;
    use mdcore::languages::{LANGUAGES, named};
    use mdcore::style::Tok;

    fn with_editor<R>(run: impl FnOnce(&Sci) -> R) -> R {
        unsafe {
            let sci = Sci::new(HWND_MESSAGE, GetModuleHandleW(None).unwrap().into()).unwrap();
            let result = run(&sci);
            let _ = DestroyWindow(sci.hwnd);
            result
        }
    }

    /// What each byte looks like.
    fn looks(sci: &Sci, language: &'static Language, text: &str) -> Vec<Look> {
        sci.load(text);
        sci.set_kind(Kind::Code(language), &LIGHT);
        sci.send(SCI_COLOURISE, 0, -1);
        (0..text.len()).map(|at| look(language.lexer, sci.send(SCI_GETSTYLEINDEXAT, at, 0) as u8)).collect()
    }

    /// Checks the first place of each piece of the text.
    fn check(name: &str, text: &str, wanted: &[(&str, Look)]) {
        let wrong = differences(name, text, wanted);
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    fn differences(name: &str, text: &str, wanted: &[(&str, Look)]) -> Vec<String> {
        let looks = with_editor(|sci| looks(sci, named(name).unwrap(), text));
        let mut wrong = Vec::new();
        for (piece, want) in wanted {
            let start = text.find(piece).unwrap_or_else(|| panic!("{piece} isn't in the sample"));
            let got = &looks[start..start + piece.len()];
            if got.iter().any(|look| look != want) {
                wrong.push(format!("{name}: {piece:?} is {got:?} instead of {want:?}"));
            }
        }
        wrong
    }

    use Look::*;

    #[test]
    fn every_language_has_colours() {
        let samples = [
            ("Batch", "rem c d\n@echo off\n:top\ngoto top\n",
                &[("rem c d", Comment), ("echo", Keyword), (":top", Name)][..]),
            ("C", "int a = 1; // c\nreturn \"s\";\n",
                &[("int", Type), ("1", Number), ("// c", Comment), ("return", Keyword), ("\"s\"", Str)]),
            ("C#", "public string a = $\"b{c}\";", &[("public", Keyword), ("string", Type), ("\"b{c}\"", Str)]),
            ("C++", "class A { bool b; };", &[("class", Keyword), ("bool", Type), ("A", Text)]),
            ("CMake", "# c\nproject(a)\nset(B \"x\")\n", &[("# c", Comment), ("project", Keyword), ("\"x\"", Str)]),
            ("CSS", "/* c */ .abc { color: red; }",
                &[("/* c */", Comment), ("abc", Name), ("color", Special), ("red", Number)]),
            ("Dart", "final int a = 1; // c\n", &[("final", Keyword), ("int", Type), ("1", Number), ("// c", Comment)]),
            ("Diff", "--- a\n+++ b\n@@ -1 +1 @@\n-old\n+new\n", &[("-old", Bad), ("+new", Str), ("@@ -1 +1 @@", Name)]),
            ("Dockerfile", "# c\nFROM rust:1\nRUN ls \"a\"\n",
                &[("# c", Comment), ("FROM", Keyword), ("RUN", Keyword), ("\"a\"", Str)]),
            ("GLSL", "#version 330\nuniform vec3 a;\n",
                &[("#version 330", Special), ("uniform", Keyword), ("vec3", Type)]),
            ("Go", "func f() string { return `a` } // c\n",
                &[("func", Keyword), ("string", Type), ("`a`", Str), ("// c", Comment)]),
            ("Groovy", "def a = 'b' // c\n", &[("def", Keyword), ("'b'", Str), ("// c", Comment)]),
            ("Haskell", "module A where\nf = 1 -- c\n",
                &[("module", Keyword), ("where", Keyword), ("1", Number), ("-- c", Comment)]),
            ("HLSL", "cbuffer A { float4 b; } // c\n", &[("cbuffer", Keyword), ("float4", Type), ("// c", Comment)]),
            ("HTML", "<p id=\"a\">b</p><!-- c -->",
                &[("<p", Name), ("id", Type), ("\"a\"", Str), ("b", Text), ("<!-- c -->", Comment)]),
            ("INI", "; c\n[a b]\nkey=1\n", &[("; c", Comment), ("[a b]", Keyword), ("key", Name)]),
            ("Java", "public int a = 1; /** c */", &[("public", Keyword), ("int", Type), ("/** c */", Comment)]),
            ("JavaScript", "const a = new Map(); // c\n", &[("const", Keyword), ("Map", Type), ("// c", Comment)]),
            ("JSON", "{\"a\": \"b\", \"c\": true, \"d\": 1} // c\n",
                &[("\"a\"", Name), ("\"b\"", Str), ("true", Keyword), ("1", Number), ("// c", Comment)]),
            ("Julia", "function f(x) # c\n  1\nend\n",
                &[("function", Keyword), ("# c", Comment), ("1", Number), ("end", Keyword)]),
            ("Kotlin", "val a: String = \"\"\"b\n\"c\" \"\"\" // d\n",
                &[("val", Keyword), ("String", Type), ("\"c\"", Str), ("// d", Comment)]),
            ("LaTeX", "\\section{a} % c\n", &[("\\section", Keyword), ("% c", Comment)]),
            ("Less", "// c\n@abc: red;\n.d { width: 1px }\n", &[("// c", Comment), ("abc", Keyword), ("1px", Number)]),
            ("Lua", "local a = 'b' -- c\nprint(a)\n",
                &[("local", Keyword), ("'b'", Str), ("-- c", Comment), ("print", Type)]),
            ("Makefile", "# c\nifdef A\nall: b\n\t$(CC)\nendif\n",
                &[("# c", Comment), ("all", Name), ("$(CC)", Type), ("ifdef", Special)]),
            ("Nim", "proc f() = # c\n  let a = \"b\"\n",
                &[("proc", Keyword), ("# c", Comment), ("\"b\"", Str), ("let", Keyword)]),
            ("Objective-C", "#import <a.h>\nNSString *a = @\"b\";\n",
                &[("#import", Special), ("NSString", Type), ("\"b\"", Str)]),
            ("Pascal", "Begin { c } x := 'a'; end.\n",
                &[("Begin", Keyword), ("{ c }", Comment), ("'a'", Str), ("end", Keyword)]),
            ("Perl", "my $a = \"b\"; # c\n", &[("my", Keyword), ("$a", Type), ("\"b\"", Str), ("# c", Comment)]),
            ("PHP", "<p>b</p><?php echo $a; // c\n",
                &[("<p", Name), ("echo", Keyword), ("$a", Type), ("// c", Comment)]),
            ("PowerShell", "Function f { Get-Item $a } # c\n",
                &[("Function", Keyword), ("Get-Item", Name), ("$a", Type), ("# c", Comment)]),
            ("Protobuf", "message A { string b = 1; } // c\n",
                &[("message", Keyword), ("string", Type), ("1", Number), ("// c", Comment)]),
            ("Python", "@d\ndef name(a): # c\n  return len(a)\n", &[
                ("@d", Special), ("def", Keyword), ("name", Name), ("# c", Comment), ("return", Keyword),
                ("len", Type),
            ]),
            ("R", "f <- function(a) TRUE # c\n", &[("function", Keyword), ("TRUE", Keyword), ("# c", Comment)]),
            ("Ruby", "def name # c\n  :a\nend\n",
                &[("def", Keyword), ("name", Name), ("# c", Comment), (":a", Name), ("end", Keyword)]),
            ("Rust", "fn f(a: &str) { b!(1) } // c\n",
                &[("fn", Keyword), ("str", Type), ("b!", Name), ("1", Number), ("// c", Comment)]),
            ("Scala", "val a: Int = 1 // c\n", &[("val", Keyword), ("Int", Type), ("1", Number), ("// c", Comment)]),
            ("SCSS", "// c\n$a: 1px;\n", &[("// c", Comment), ("$a", Type)]),
            ("Shell", "if [ $a ]; then echo \"b\"; fi # c\n",
                &[("if", Keyword), ("$a", Type), ("\"b\"", Str), ("fi", Keyword), ("# c", Comment)]),
            ("SQL", "SELECT 'a' FROM b -- c\n",
                &[("SELECT", Keyword), ("'a'", Str), ("FROM", Keyword), ("-- c", Comment)]),
            ("Svelte", "<script>let a = 1;</script><p>b</p>", &[("<script>", Name), ("let", Keyword), ("1", Number)]),
            ("Swift", "let a: Int = 1 // c\n", &[("let", Keyword), ("Int", Type), ("1", Number), ("// c", Comment)]),
            ("TOML", "# c\n[a]\nb = \"d\"\ne = true\n",
                &[("# c", Comment), ("[a]", Type), ("b", Name), ("\"d\"", Str), ("true", Keyword)]),
            ("TypeScript", "interface A { b: string } // c\n",
                &[("interface", Keyword), ("string", Type), ("// c", Comment)]),
            ("Visual Basic", "Dim a As String ' c\n", &[("Dim", Keyword), ("As", Keyword), ("' c", Comment)]),
            ("Vue", "<template><p :a=\"c\">b</p></template>", &[("<template>", Name), ("\"c\"", Str), ("</p>", Name)]),
            ("XML", "<?xml version=\"1.0\"?><a b=\"c\"><!-- d --></a>",
                &[("<a", Name), ("\"c\"", Str), ("<!-- d -->", Comment)]),
            ("YAML", "# c\nname: true\n", &[("# c", Comment), ("name", Name), ("true", Keyword)]),
            ("Zig", "const a: u8 = 1; // c\n", &[("const", Keyword), ("u8", Type), ("1", Number), ("// c", Comment)]),
        ];
        assert_eq!(samples.map(|sample| sample.0).as_slice(), LANGUAGES.iter().map(|one| one.name).collect::<Vec<_>>());
        let wrong: Vec<_> = samples.iter().flat_map(|(name, text, wanted)| differences(name, text, wanted)).collect();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn every_language_has_its_module_and_options() {
        with_editor(|sci| {
            for language in LANGUAGES {
                sci.set_kind(Kind::Code(language), &LIGHT);
                assert_ne!(sci.send(SCI_GETLEXER, 0, 0), 0, "{} has no module {}", language.name, language.lexer);
                for (name, _) in language.options {
                    let mut known = vec![0u8; sci.send(SCI_PROPERTYNAMES, 0, 0) as usize + 1];
                    sci.send(SCI_PROPERTYNAMES, 0, known.as_mut_ptr() as isize);
                    let known = String::from_utf8_lossy(&known);
                    let is_known = known.trim_end_matches('\0').split('\n').any(|known| known == *name);
                    // That module doesn't tell which options it has.
                    assert!(is_known || language.lexer == "css", "{}: {name}", language.name);
                }
            }
        });
    }

    #[test]
    fn hard_places() {
        check("Rust", "let a = r#\"x \"y\" z\"#; /* a /* b */ still */ fn", &[
            ("r#\"x \"y\" z\"#", Str), ("still */", Comment), ("fn", Keyword),
        ]);
        check("Rust", "fn f<'a>(b: &'a str) { 'c' }", &[("'a", Special), ("'c'", Str), ("str", Type)]);
        check("JavaScript", "const r = /[\"']/g; const t = `a ${b + \"}\"} c`; let k = 1;", &[
            ("/[\"']/g", Str), ("`a ", Str), (" c`", Str), ("let", Keyword), ("1", Number),
        ]);
        check("Python", "x = f\"a{b}\" # c\nd = '''e\n'f' '''\ndef", &[
            ("# c", Comment), ("'f'", Str), ("def", Keyword),
        ]);
        check("C", "#define X(a) \\\n  a\nchar *s = \"a\\\nb\"; int i;", &[
            ("a\n", Special), ("char", Type), ("int", Type),
        ]);
        check("C#", "var p = @\"C:\\dir\\\"; var q = 1;", &[("@\"C:\\dir\\\"", Str), ("q", Text), ("1", Number)]);
        check("HTML", "<p>It's \"fine\"</p><script>let x = 'a'; // c\n</script><b>", &[
            ("It's \"fine\"", Text), ("let", Keyword), ("'a'", Str), ("// c", Comment), ("<b>", Name),
        ]);
        check("CSS", "a:hover { color: #ff0000; width: 10px } @media print {}", &[
            ("hover", Type), ("color", Special), ("#ff0000", Number), ("10px", Number), ("media", Keyword),
        ]);
        check("YAML", "name: test # c\nurl: http://a.b\nitem: it's\nnext: 1", &[
            ("name", Name), ("# c", Comment), ("url", Name), ("next", Name), ("1", Number),
        ]);
        check("Shell", "cat <<EOF\nit's if text\nEOF\necho ${#b} 'x\ny' # c\n", &[
            ("it's if text", Str), ("echo", Keyword), ("${#b}", Type), ("'x\ny'", Str), ("# c", Comment),
        ]);
        check("SQL", "SELECT 'it''s' FROM t", &[("'it''s'", Str), ("FROM", Keyword)]);
        check("Go", "s := `a\\`\nvar x = 1", &[("`a\\`", Str), ("var", Keyword)]);
        check("PHP", "<h1>It's</h1>\n<?php $a = 'x'; # c\n?><b>", &[
            ("It's", Text), ("'x'", Str), ("# c", Comment), ("<b>", Name),
        ]);
    }

    #[test]
    fn the_kind_of_a_page_is_no_mistake() {
        for name in ["HTML", "XML", "PHP", "Vue", "Svelte"] {
            check(name, "<!DOCTYPE html>\n<b>", &[("DOCTYPE html", Special), ("<b>", Name)]);
        }
        check("HTML", "<!doctype html>\n<b>", &[("doctype html", Special), ("<b>", Name)]);
        check("XML", "<!DOCTYPE a [ <!ELEMENT b (#PCDATA)> ]>\n<b>", &[("ELEMENT", Special), ("<b>", Name)]);
    }

    #[test]
    fn marks_make_comments_in_every_language() {
        for language in LANGUAGES {
            let end = language.ends.first().copied().unwrap_or_default();
            let Some(marks) = comments::marks(language, end, 0) else { continue };
            let line = match language.lexer {
                "json" => "\"a\": 1",
                "css" => "a { b: c; }",
                _ => "a = 1",
            };
            let mut text = line.to_string();
            for edit in comments::toggle(line, marks).unwrap().into_iter().rev() {
                text.replace_range(edit.at..edit.at + edit.remove, &edit.insert);
            }
            // One module leaves out the last letter of a file.
            let text = format!("{text}\n");
            let looks = with_editor(|sci| looks(sci, language, &text));
            let is_comment = looks[..text.len() - 1].iter().all(|look| *look == Comment);
            assert!(is_comment, "{}: {text:?} is {looks:?}", language.name);
        }
    }

    #[test]
    fn blocks_can_be_folded() {
        for (name, text, lines) in [
            ("C++", "void f() {\n  a();\n}\nint b;\n", 0..=2),
            ("C#", "class A {\n  int b;\n}\n", 0..=2),
            ("Rust", "fn f() {\n    a();\n\n}\nfn g() {}\n", 0..=3),
            ("JavaScript", "function f() {\n  a();\n}\n", 0..=2),
            ("JSON", "{\n  \"a\": 1\n}\n", 0..=2),
            ("CSS", "a {\n  b: c;\n}\n", 0..=2),
            ("Python", "def f():\n    a()\n    b()\nc()\n", 0..=2),
            ("YAML", "a:\n  b: 1\n  c: 2\nd: 3\n", 0..=2),
            ("HTML", "<div>\n  <p>a</p>\n</div>\n<b>c</b>\n", 0..=2),
            ("XML", "<a>\n  <b/>\n</a>\n", 0..=2),
            ("PHP", "<?php\nfunction f() {\n  a();\n}\n", 1..=3),
            ("Shell", "if a; then\n  b\nfi\nc\n", 0..=2),
            ("PowerShell", "function f {\n  a\n}\n", 0..=2),
            ("Lua", "function f()\n  a()\nend\n", 0..=2),
            ("Ruby", "def f\n  a\nend\nb\n", 0..=2),
            ("SQL", "begin\n  select 1;\nend;\n", 0..=2),
            ("INI", "[a]\nb=1\n[c]\n", 0..=1),
        ] {
            with_editor(|sci| {
                let language = named(name).unwrap();
                assert!(language.folds(), "{name}");
                looks(sci, language, text);
                let hidden = || {
                    let is_hidden = |line: &usize| sci.send(SCI_GETLINEVISIBLE, *line, 0) == 0;
                    (0..text.lines().count()).filter(is_hidden).collect::<Vec<_>>()
                };
                sci.fold(*lines.start());
                assert_eq!(hidden(), (lines.start() + 1..=*lines.end()).collect::<Vec<_>>(), "{name}");
                // A place in there comes to light when it is gone to.
                let place = sci.line_range(*lines.end()).start;
                sci.select(place..place);
                assert!(hidden().is_empty(), "{name}");
                sci.fold(*lines.start());
                sci.set_kind(Kind::Plain, &LIGHT);
                assert!(hidden().is_empty(), "{name}");
            });
        }
        assert!(!named("Batch").unwrap().folds() && !named("Makefile").unwrap().folds());
    }

    #[test]
    fn the_empty_last_line_belongs_to_no_block() {
        for language in LANGUAGES.iter().filter(|language| language.folds()) {
            for text in ["a {\n  b {\n    c\n  }\n}\n", "a(\n  b\n)\n", "<a>\n  <b>\n  </b>\n</a>\n", "/*\n a\n*/\n"] {
                with_editor(|sci| {
                    looks(sci, language, text);
                    let last = text.lines().count();
                    let shows = || sci.send(SCI_GETLINEVISIBLE, last, 0) != 0;
                    sci.fold_all();
                    assert!(shows(), "{}: {text:?}", language.name);
                    sci.unfold_all();
                    sci.fold(0);
                    assert!(shows(), "{}: {text:?}, only the first", language.name);
                });
            }
        }
    }

    #[test]
    fn another_file_starts_unfolded() {
        with_editor(|sci| {
            looks(sci, named("Rust").unwrap(), "fn f() {\n    a();\n}\n");
            sci.fold(0);
            sci.load("fn g() {\n    b();\n}\n");
            sci.send(SCI_COLOURISE, 0, -1);
            assert!((0..4).all(|line| sci.send(SCI_GETLINEVISIBLE, line, 0) != 0));
            assert_ne!(sci.send(SCI_GETFOLDEXPANDED, 0, 0), 0);
        });
    }

    #[test]
    fn a_hash_in_a_script_is_only_a_name() {
        let text = "class A {\n  #a = 0;\n  #inc(x) {\n    b();\n  }\n}\n";
        with_editor(|sci| {
            for name in ["JavaScript", "TypeScript", "Swift"] {
                looks(sci, named(name).unwrap(), text);
                let at = |mark: &str| text.find(mark).unwrap();
                let partner = |place: usize| sci.bracket_at(place + 1, usize::MAX);
                let (method, class) = (at(") {") + 2, at("A {") + 2);
                assert_eq!(partner(method), Some((method, Some(at("  }") + 2))), "{name}");
                assert_eq!(partner(class), Some((class, Some(text.len() - 2))), "{name}");
            }
        });
        check("Swift", "let p = #\"\"\"\nx\n\"\"\"#\nlet q = 1\n", &[("x", Str), ("1", Number)]);
        check("HTML", "<% if (a) { // it\n b = \"(\"; %>", &[("if", Keyword), ("// it", Comment), ("\"(", Str)]);
    }

    #[test]
    fn brackets_beyond_the_colours() {
        with_editor(|sci| {
            let text = "fn f() {\n    g(\"}\");\n}";
            looks(sci, named("Rust").unwrap(), text);
            let last = Some((7, Some(text.len() - 1)));
            sci.send(SCI_STARTSTYLING, 9, 0);
            assert_eq!(sci.bracket_at(8, usize::MAX), last);
            sci.send(SCI_STARTSTYLING, 9, 0);
            assert_eq!(sci.bracket_at(8, 2), None);
            // What has no partner takes all of the text to tell.
            looks(sci, named("Rust").unwrap(), "f(\")\"\n");
            sci.send(SCI_STARTSTYLING, 2, 0);
            assert_eq!(sci.bracket_at(2, usize::MAX), Some((1, None)));
        });
    }

    #[test]
    fn brackets_find_their_partners() {
        with_editor(|sci| {
            let text = "f(\")\", [1, 2]) // (\n)";
            looks(sci, named("Rust").unwrap(), text);
            let at = |place: usize| sci.bracket_at(place, usize::MAX);
            assert_eq!(at(1), Some((1, Some(13))));
            assert_eq!(at(2), Some((1, Some(13))));
            assert_eq!(at(14), Some((13, Some(1))));
            // The one before the caret comes first.
            assert_eq!(at(13), Some((12, Some(7))));
            // Not in text, and not in a comment.
            assert_eq!((at(4), at(text.find("(\n").unwrap() + 1)), (None, None));
            assert_eq!(at(text.len()), Some((text.len() - 1, None)));
            assert_eq!(at(0), None);
            assert_eq!(sci.bracket_at(6, usize::MAX), None);
        });
    }

    #[test]
    fn going_on_in_the_middle_gives_the_same_as_from_the_start() {
        with_editor(|sci| {
            let rust = named("Rust").unwrap();
            let before = looks(sci, rust, "fn a() {}\n/* b\n c */ fn d() {}\n");
            // This is how the program styles after a change.
            sci.send(SCI_COLOURISE, sci.line_range(2).start, -1);
            let after: Vec<Look> =
                (0..sci.len()).map(|at| look("rust", sci.send(SCI_GETSTYLEINDEXAT, at, 0) as u8)).collect();
            assert_eq!(before, after);
        });
    }

    #[test]
    fn going_back_leaves_nothing_behind() {
        with_editor(|sci| {
            let text = "# Title\n\n```\n/* a\n```\n\nlet b = 1;\n";
            let styles = || (0..text.len()).map(|at| sci.send(SCI_GETSTYLEINDEXAT, at, 0)).collect::<Vec<_>>();
            let fore = |style: Tok| sci.send(SCI_STYLEGETFORE, style as usize, 0);
            sci.load(text);
            sci.set_kind(Kind::Markdown, &LIGHT);
            sci.style_to(text.len());
            let (markdown, heading) = (styles(), fore(Tok::Heading));
            assert_eq!(heading, bgr(LIGHT.heading));
            for language in ["Rust", "HTML", "Python"] {
                sci.set_kind(Kind::Code(named(language).unwrap()), &LIGHT);
                sci.send(SCI_COLOURISE, 0, -1);
                assert_ne!(styles(), markdown);
                sci.set_kind(Kind::Markdown, &LIGHT);
                assert_eq!(sci.send(SCI_GETLEXER, 0, 0), 0);
                sci.style_to(text.len());
                assert_eq!((styles(), fore(Tok::Heading)), (markdown.clone(), heading), "{language}");
            }
            sci.set_kind(Kind::Plain, &LIGHT);
            sci.style_to(text.len());
            assert!(styles().iter().all(|style| *style == 0));
        });
    }

    #[test]
    fn another_theme_or_font_keeps_the_colours_of_code() {
        with_editor(|sci| {
            sci.set_kind(Kind::Code(named("Rust").unwrap()), &LIGHT);
            assert_eq!(sci.send(SCI_STYLEGETFORE, 6, 0), bgr(LIGHT.keyword));
            sci.set_look(&DARK, "Consolas", 12);
            assert_eq!(sci.send(SCI_STYLEGETFORE, 6, 0), bgr(DARK.keyword));
            assert_eq!(sci.send(SCI_STYLEGETFORE, 19, 0), bgr(DARK.names));
            assert_eq!(sci.send(SCI_STYLEGETBOLD, 2, 0), 0);
        });
    }

    #[test]
    fn all_colours_can_be_read() {
        let light = |colour: u32| {
            let part = |shift: u32| {
                let part = (colour >> shift & 255) as f64 / 255.0;
                if part <= 0.04045 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
        };
        for theme in [&LIGHT, &DARK] {
            for look in [Text, Keyword, Type, Name, Str, Number, Comment, Special, Bad] {
                let (one, two) = (light(colour(theme, look)), light(theme.editor));
                let contrast = (one.max(two) + 0.05) / (one.min(two) + 0.05);
                assert!(contrast >= 4.5, "{look:?} has only {contrast:.2}, dark {}", theme.dark);
            }
        }
    }

    #[test]
    fn a_text_beside_the_editor_has_the_same_colours() {
        let text = "// é\nfn a() -> u8 { \"x\"; 12 }\r\n";
        let (kind, styles) = styles_of(Path::new("a.rs"), text).unwrap();
        let of = |part: &str| colour_of(&DARK, kind, styles[text.find(part).unwrap()]);
        assert_eq!(styles.len(), text.len());
        assert_eq!([of("//"), of("fn"), of("\"x"), of("12"), of("{")], [
            DARK.comment, DARK.keyword, DARK.string, DARK.number, DARK.text,
        ]);
        let text = "# Title\n\ntext `code`\n";
        let (kind, styles) = styles_of(Path::new("a.md"), text).unwrap();
        let of = |part: &str| colour_of(&LIGHT, kind, styles[text.find(part).unwrap()]);
        assert_eq!([of("Title"), of("text"), of("code")], [LIGHT.heading, LIGHT.text, LIGHT.string]);
        assert!(styles_of(Path::new("a.txt"), "fn a() {}").is_none() && styles_of(Path::new("a.rs"), "").is_none());
    }

    #[test]
    fn colours_come_on_several_threads_at_once() {
        std::thread::scope(|scope| {
            for name in ["a.rs", "a.py", "a.md", "a.ts", "a.html", "a.css"] {
                scope.spawn(move || {
                    for _ in 0..10 {
                        assert!(styles_of(Path::new(name), &"def a(): # x\n".repeat(50)).is_some());
                    }
                });
            }
        });
    }
}
