//! Colours for source code in the editor. Lexilla finds the pieces, inside of Scintilla.
use std::ffi::{CString, c_char, c_void};

use mdcore::languages::{Kind, Language, Look, look};
use windows::Win32::Graphics::Gdi::InvalidateRect;

use crate::sci::*;
use crate::theme::{Theme, bgr};

unsafe extern "C" {
    /// In `lexers.cxx`. Null if there is no module with that name.
    fn create_lexer(name: *const c_char) -> *mut c_void;
}

/// Scintilla has uses of its own for these styles.
const RESERVED: std::ops::RangeInclusive<usize> = 32..=39;
/// The highest style that a module uses.
const LAST: usize = 127;

impl Sci {
    /// Shows the text as markdown, as plain text or as code in a language.
    pub fn set_kind(&self, kind: Kind, theme: &Theme) {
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
        // A jump to the end of a long file shows it at once, and its colours as soon as they are there.
        let idle = if is_code { SC_IDLESTYLING_TOVISIBLE } else { SC_IDLESTYLING_NONE };
        self.send(SCI_SETIDLESTYLING, idle as usize, 0);
        self.set_colours(theme);
        // It all gets its colours again when it is drawn.
        self.send(SCI_STARTSTYLING, 0, 0);
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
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
        for (name, value) in language.options {
            let (name, value) = (format!("{name}\0"), format!("{value}\0"));
            self.send(SCI_SETPROPERTY, name.as_ptr() as usize, value.as_ptr() as isize);
        }
        for (list, words) in language.words {
            self.send_str(SCI_SETKEYWORDS, *list, words);
        }
        true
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{DARK, LIGHT};
    use mdcore::languages::{LANGUAGES, named};
    use mdcore::style::Tok;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, HWND_MESSAGE};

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
}
