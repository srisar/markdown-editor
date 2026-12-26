//! A small highlighter for code blocks in the viewer.
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tok {
    Keyword,
    Str,
    Comment,
    Number,
}

/// Languages to choose from: what they are called, and what is written in the markdown.
pub const LANGUAGES: [(&str, &str); 31] = [
    ("Bash", "bash"), ("C", "c"), ("C++", "cpp"), ("C#", "csharp"), ("CSS", "css"), ("Dart", "dart"),
    ("Dockerfile", "dockerfile"), ("Go", "go"), ("HTML", "html"), ("INI", "ini"), ("Java", "java"),
    ("JavaScript", "javascript"), ("JSON", "json"), ("Kotlin", "kotlin"), ("Lua", "lua"),
    ("Makefile", "makefile"), ("PHP", "php"), ("PowerShell", "powershell"), ("Python", "python"),
    ("R", "r"), ("Ruby", "ruby"), ("Rust", "rust"), ("Scala", "scala"), ("SCSS", "scss"), ("SQL", "sql"),
    ("Swift", "swift"), ("TOML", "toml"), ("TypeScript", "typescript"), ("Vue", "vue"), ("XML", "xml"),
    ("YAML", "yaml"),
];

/// What else people write for some of them.
pub const SHORT_NAMES: [(&str, &str); 18] = [
    ("c#", "csharp"), ("c++", "cpp"), ("cc", "cpp"), ("cs", "csharp"), ("docker", "dockerfile"), ("golang", "go"),
    ("js", "javascript"), ("kt", "kotlin"), ("mjs", "javascript"), ("ps1", "powershell"), ("pwsh", "powershell"),
    ("py", "python"), ("rb", "ruby"), ("rs", "rust"), ("sh", "bash"), ("shell", "bash"), ("ts", "typescript"),
    ("yml", "yaml"),
];

/// What the language that is written in the markdown is called.
pub fn language_name(tag: &str) -> Option<&'static str> {
    let tag = tag.to_ascii_lowercase();
    let tag = SHORT_NAMES.iter().find(|(short, _)| *short == tag).map_or(tag.as_str(), |(_, tag)| tag);
    LANGUAGES.iter().find(|language| language.1 == tag).map(|(name, _)| *name)
}

/// Whether code in this language gets colours.
pub fn is_known(tag: &str) -> bool {
    language(tag).is_some()
}

/// Finds coloured ranges. Unknown languages get none.
pub fn highlight(lang: &str, text: &str) -> Vec<(Range<usize>, Tok)> {
    let Some(lang) = language(&lang.to_ascii_lowercase()) else { return Vec::new() };
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let rest = &text[at..];
        let c = bytes[at];
        let line_end = || at + rest.find('\n').unwrap_or(rest.len());
        let (end, tok) = if let Some((_, close)) = lang.block.filter(|(open, _)| rest.starts_with(open)) {
            let end = rest.find(close).map_or(text.len(), |found| at + found + close.len());
            (end, Some(Tok::Comment))
        } else if lang.line.is_some_and(|mark| rest.starts_with(mark)) && starts_comment(&lang, bytes, at) {
            (line_end(), Some(Tok::Comment))
        } else if lang.triple && (rest.starts_with("\"\"\"") || rest.starts_with("'''")) {
            let end = rest[3..].find(&rest[..3]).map_or(text.len(), |found| at + found + 6);
            (end, Some(Tok::Str))
        } else if lang.quotes.as_bytes().contains(&c) {
            if c == b'\'' && lang.lifetimes && !is_char_literal(&rest[1..]) {
                (at + 1, None)
            } else {
                (string_end(bytes, at), Some(Tok::Str))
            }
        } else if c.is_ascii_digit() {
            let len = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '_');
            (at + len.unwrap_or(rest.len()), Some(Tok::Number))
        } else if is_word(c) {
            let len = bytes[at..].iter().take_while(|&&b| is_word(b)).count();
            let word = &rest[..len];
            let known = lang.words.split(' ').any(|k| {
                if lang.any_case { k.eq_ignore_ascii_case(word) } else { k == word }
            });
            (at + len, known.then_some(Tok::Keyword))
        } else {
            (at + 1, None)
        };
        if let Some(tok) = tok {
            out.push((at..end, tok));
        }
        at = end;
    }
    out
}

struct Lang {
    words: &'static str,
    line: Option<&'static str>,
    block: Option<(&'static str, &'static str)>,
    quotes: &'static str,
    triple: bool,
    lifetimes: bool,
    any_case: bool,
}

const C_LIKE: Lang = Lang {
    words: "",
    line: Some("//"),
    block: Some(("/*", "*/")),
    quotes: "\"'",
    triple: false,
    lifetimes: false,
    any_case: false,
};

const HASH: Lang = Lang { line: Some("#"), block: None, ..C_LIKE };

fn language(name: &str) -> Option<Lang> {
    Some(match name {
        "rust" | "rs" => Lang {
            words: "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while",
            lifetimes: true,
            ..C_LIKE
        },
        "c" | "h" | "cpp" | "c++" | "cc" | "cxx" | "hpp" => Lang {
            words: "auto bool break case catch char class const constexpr continue default delete do double else enum explicit extern false final float for friend goto if inline int long namespace new noexcept nullptr operator override private protected public return short signed sizeof static struct switch template this throw true try typedef typename union unsigned using virtual void volatile while",
            ..C_LIKE
        },
        "cs" | "csharp" | "c#" | "java" | "kotlin" | "kt" | "swift" | "scala" | "dart" => Lang {
            words: "abstract as async await base bool boolean break byte case catch char class companion const continue data decimal default do double else enum extends extension false final finally float for foreach fun func guard if implements import in init int interface internal is let long namespace new nil null object out override package private protected public readonly record ref return sealed short static string struct super switch this throw throws true try typeof using val var virtual void when where while yield",
            ..C_LIKE
        },
        "js" | "javascript" | "jsx" | "ts" | "typescript" | "tsx" | "mjs" => Lang {
            words: "any as async await boolean break case catch class const continue debugger default delete do else enum export extends false finally for from function if implements import in instanceof interface keyof let new null number of private protected public readonly return static string super switch this throw true try type typeof undefined var void while with yield",
            quotes: "\"'`",
            ..C_LIKE
        },
        "go" | "golang" => Lang {
            words: "break case chan const continue default defer else fallthrough false for func go goto if import interface map nil package range return select struct switch true type var",
            quotes: "\"'`",
            ..C_LIKE
        },
        "php" => Lang {
            words: "abstract as break case catch class const continue default echo else elseif extends false final finally fn for foreach function if implements interface namespace new null private protected public return static switch throw true try use var while",
            ..C_LIKE
        },
        "css" | "scss" | "less" => Lang { line: None, ..C_LIKE },
        "json" | "jsonc" | "json5" => Lang { words: "true false null", quotes: "\"", ..C_LIKE },
        "py" | "python" => Lang {
            words: "False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield",
            triple: true,
            ..HASH
        },
        "rb" | "ruby" => Lang {
            words: "alias and begin break case class def do else elsif end ensure false for if in module next nil not or redo rescue retry return self super then true undef unless until when while yield",
            ..HASH
        },
        "sh" | "bash" | "shell" | "zsh" => Lang {
            words: "case do done elif else esac export fi for function if in local return then until while",
            ..HASH
        },
        "powershell" | "ps1" | "pwsh" => Lang {
            words: "begin break catch continue do else elseif end exit filter finally for foreach function if in param process return switch throw trap try until while",
            block: Some(("<#", "#>")),
            any_case: true,
            ..HASH
        },
        "yaml" | "yml" | "toml" | "ini" | "dockerfile" | "makefile" | "r" => {
            Lang { words: "true false null", ..HASH }
        }
        "sql" => Lang {
            words: "add all alter and as asc begin between by case check column commit constraint create cross default delete desc distinct drop else end exists foreign from full group having if in index inner insert into is join key left like limit not null offset on or order outer primary references right rollback select set table then union unique update values view when where with",
            line: Some("--"),
            any_case: true,
            ..C_LIKE
        },
        "lua" => Lang {
            words: "and break do else elseif end false for function goto if in local nil not or repeat return then true until while",
            line: Some("--"),
            block: Some(("--[[", "]]")),
            ..C_LIKE
        },
        "html" | "xml" | "svg" | "vue" => {
            Lang { line: None, block: Some(("<!--", "-->")), quotes: "\"", ..C_LIKE }
        }
        _ => return None,
    })
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// `#` starts a comment only at the start of a word, so `$#` and `a#b` don't count.
fn starts_comment(lang: &Lang, bytes: &[u8], at: usize) -> bool {
    lang.line != Some("#") || at == 0 || bytes[at - 1].is_ascii_whitespace()
}

fn is_char_literal(after_quote: &str) -> bool {
    let mut chars = after_quote.chars();
    match chars.next() {
        Some('\\') => true,
        Some(_) => chars.next() == Some('\''),
        None => false,
    }
}

fn string_end(bytes: &[u8], start: usize) -> usize {
    let quote = bytes[start];
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 1,
            b if b == quote => return at + 1,
            b'\n' if quote != b'`' => return at,
            _ => {}
        }
        at += 1;
    }
    // An escape may have been the last byte.
    bytes.len()
}
