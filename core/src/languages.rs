//! The languages of source files: how to tell them from a file, and what their colouring needs to know.
//!
//! The colouring itself is Lexilla's. It takes words in numbered lists, and gives every piece of the text a style
//! number, with a meaning that differs from module to module.
use std::path::{Path, PathBuf};

use crate::links::is_markdown;

pub struct Language {
    pub name: &'static str,
    /// Lexilla's module.
    pub lexer: &'static str,
    /// Endings of file names, in small letters.
    pub ends: &'static [&'static str],
    /// Whole file names, in small letters.
    pub names: &'static [&'static str],
    /// What runs such files, for the first line of a script.
    pub programs: &'static [&'static str],
    /// Lists of words, by the number that the module has for them.
    pub words: &'static [(usize, &'static str)],
    pub options: &'static [(&'static str, &'static str)],
    /// Whether its lines are indented with tabs.
    pub tabs: bool,
}

impl Language {
    /// Whether its module knows which lines belong together.
    pub fn folds(&self) -> bool {
        !matches!(self.lexer, "batch" | "makefile")
    }

    /// Whether a dash can be within a word, as in `font-size`.
    pub fn has_dashes(&self) -> bool {
        matches!(self.lexer, "css" | "hypertext" | "xml" | "yaml" | "toml" | "props" | "powershell")
    }

    /// Whether its words can be written in capitals as well.
    pub fn ignores_case(&self) -> bool {
        matches!(self.lexer, "sql" | "vb" | "pascal" | "batch")
    }

    /// Whether a colon at the end of a line starts a block.
    pub fn has_colon_blocks(&self) -> bool {
        matches!(self.lexer, "python" | "nim" | "yaml")
    }

    /// Whether a single quote often stands alone, as in `&'a str` or before a comment.
    pub fn has_lone_quotes(&self) -> bool {
        matches!(self.lexer, "rust" | "vb")
    }
}

/// What a document is.
#[derive(Clone, Copy)]
pub enum Kind {
    Markdown,
    Plain,
    Code(&'static Language),
}

impl std::fmt::Debug for Kind {
    fn fmt(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
        out.write_str(self.name())
    }
}

impl PartialEq for Kind {
    fn eq(&self, other: &Kind) -> bool {
        match (self, other) {
            (Kind::Markdown, Kind::Markdown) | (Kind::Plain, Kind::Plain) => true,
            (Kind::Code(one), Kind::Code(two)) => one.name == two.name,
            _ => false,
        }
    }
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Markdown => "Markdown",
            Kind::Plain => "Plain text",
            Kind::Code(language) => language.name,
        }
    }

    /// The one that has this name.
    pub fn named(name: &str) -> Option<Kind> {
        let plain = [Kind::Markdown, Kind::Plain].into_iter().find(|kind| kind.name() == name);
        plain.or_else(|| named(name).map(Kind::Code))
    }
}

/// What a piece of code looks like. Every language shares these.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Text,
    Keyword,
    /// Types, variables with a sign, and what a language brings along.
    Type,
    /// What something is called: tags, keys, functions where they are made.
    Name,
    Str,
    Number,
    Comment,
    /// Lines and words for the tools around a language, such as `#include`.
    Special,
    Bad,
}

/// Bigger files open as plain text, because a jump to their end would take too long.
pub const MOST_COLOURED: usize = 50_000_000;
/// The same for a single line in the languages that are slow with it.
const LONGEST_LINE: usize = 20_000;

pub fn named(name: &str) -> Option<&'static Language> {
    LANGUAGES.iter().find(|language| language.name == name)
}

/// What to look for when the languages are searched.
pub fn search_words(language: &Language) -> String {
    let Language { name, ends, names, programs, .. } = language;
    let mut words = vec![*name];
    for word in ends.iter().chain(*names).chain(*programs) {
        if !words.contains(word) {
            words.push(word);
        }
    }
    words.join(" ")
}

/// Tells what a file is by its name, or by its first line if the name says nothing.
pub fn kind_of(path: &Path, text: &str) -> Kind {
    let kind = kind_by_name(path).or_else(|| by_first_line(text).map(Kind::Code));
    match kind {
        Some(Kind::Code(_)) if text.len() > MOST_COLOURED => Kind::Plain,
        // These need minutes for a line of a megabyte.
        Some(Kind::Code(language))
            if matches!(language.lexer, "batch" | "perl")
                && text.split(['\r', '\n']).any(|line| line.len() > LONGEST_LINE) =>
        {
            Kind::Plain
        }
        kind => kind.unwrap_or(Kind::Plain),
    }
}

/// The name without an ending that was added to it, if it is one that a language has without, such as a Makefile.
pub fn without_added(path: &Path, ending: &str) -> Option<PathBuf> {
    let name = path.file_stem()?;
    let is_added = path.extension().is_some_and(|end| end.eq_ignore_ascii_case(ending));
    let lower = name.to_string_lossy().to_lowercase();
    let is_known = LANGUAGES.iter().any(|language| language.names.contains(&lower.as_str()));
    (is_added && is_known).then(|| path.with_file_name(name))
}

/// What a file is, if its name says so.
pub fn kind_by_name(path: &Path) -> Option<Kind> {
    if is_markdown(path) {
        return Some(Kind::Markdown);
    }
    let lower = |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().to_lowercase();
    let (name, end) = (lower(path.file_name()), lower(path.extension()));
    let by_name = LANGUAGES.iter().find(|language| language.names.contains(&name.as_str()));
    let known = by_name.or_else(|| LANGUAGES.iter().find(|language| language.ends.contains(&end.as_str())));
    match known {
        None => matches!(end.as_str(), "txt" | "log").then_some(Kind::Plain),
        known => known.map(Kind::Code),
    }
}

fn by_first_line(text: &str) -> Option<&'static Language> {
    let line = text.trim_start_matches('\u{FEFF}').lines().next()?;
    if let Some(command) = line.strip_prefix("#!") {
        let mut words = command.split_whitespace();
        let program = |word: &str| word.rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
        let mut name = program(words.next()?);
        if name == "env" {
            name = program(words.find(|word| !word.starts_with('-') && !word.contains('='))?);
        }
        // Such as python3.12.
        let name = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        return LANGUAGES.iter().find(|language| language.programs.contains(&name));
    }
    let is = |start: &str| line.get(..start.len()).is_some_and(|found| found.eq_ignore_ascii_case(start));
    match () {
        () if is("<?xml") => named("XML"),
        () if is("<?php") => named("PHP"),
        () if is("<!doctype html") || is("<html") => named("HTML"),
        () => None,
    }
}

/// What a style number of a module means.
pub fn look(lexer: &str, style: u8) -> Look {
    looks(lexer).iter().find(|(_, styles)| styles.contains(&style)).map_or(Look::Text, |(look, _)| *look)
}

/// The numbers are in Lexilla's `SciLexer.h`. What isn't here looks like any text.
fn looks(lexer: &str) -> &'static [(Look, &'static [u8])] {
    use Look::*;
    match lexer {
        "bash" => &[(Keyword, &[4]), (Type, &[9, 10]), (Str, &[5, 6, 11, 13]), (Number, &[3]), (Comment, &[2]),
            (Special, &[12]), (Bad, &[1])],
        "batch" => &[(Keyword, &[2]), (Type, &[5]), (Name, &[3]), (Comment, &[1, 8]), (Special, &[4])],
        "cmake" => &[(Keyword, &[5, 9, 10, 11, 12]), (Type, &[7, 13]), (Name, &[6, 8]), (Str, &[2, 3, 4]),
            (Number, &[14]), (Comment, &[1])],
        "cpp" => &[(Keyword, &[5]), (Type, &[16, 19]), (Str, &[6, 7, 12, 13, 14, 20, 21, 22, 25]), (Number, &[4, 8]),
            (Comment, &[1, 2, 3, 15, 17, 18, 23, 24, 26]), (Special, &[9]), (Name, &[27])],
        "css" => &[(Keyword, &[11, 12, 22]), (Type, &[3, 4, 16, 18, 20, 21, 23]), (Name, &[1, 2, 10]),
            (Special, &[6, 7, 15, 17, 19]), (Str, &[13, 14]), (Number, &[8]), (Comment, &[9])],
        "dart" => &[(Keyword, &[23, 24, 25]), (Type, &[15, 26]), (Str, &[5, 6, 7, 8, 9, 10, 11, 12, 27]),
            (Name, &[13, 18, 21]), (Number, &[20]), (Comment, &[1, 2, 3, 4]), (Special, &[22])],
        "diff" => &[(Special, &[2, 3]), (Name, &[4]), (Bad, &[5, 9, 11]), (Str, &[6, 8, 10]), (Keyword, &[7]),
            (Comment, &[1])],
        "haskell" => &[(Keyword, &[2, 20]), (Type, &[6, 8, 9, 12]), (Name, &[7, 10]), (Str, &[4, 5, 19]),
            (Number, &[3]), (Comment, &[13, 14, 15, 16, 21]), (Special, &[17, 18, 22])],
        "hypertext" | "xml" => &[(Name, &[1, 2, 11, 14]), (Type, &[3, 4, 104, 123, 126]),
            (Str, &[6, 7, 19, 24, 25, 48, 49, 51, 52, 53, 63, 64, 66, 67, 68, 94, 95, 97, 98, 119, 120]),
            (Number, &[5, 45, 60, 93, 122]), (Keyword, &[10, 47, 62, 96, 121]),
            (Comment, &[9, 20, 29, 30, 42, 43, 44, 57, 58, 59, 92, 124, 125]),
            (Special, &[12, 13, 15, 16, 17, 18, 21, 22, 23, 27, 28, 31]), (Bad, &[26])],
        "json" => &[(Name, &[4, 12]), (Str, &[2, 3, 9, 10]), (Special, &[5]), (Number, &[1]), (Keyword, &[11]),
            (Comment, &[6, 7]), (Bad, &[13])],
        "julia" => &[(Keyword, &[3, 5]), (Type, &[4, 18, 20]), (Name, &[11]), (Str, &[6, 10, 14, 15, 16, 17]),
            (Number, &[2]), (Comment, &[1]), (Special, &[12, 13])],
        "latex" => &[(Keyword, &[1, 9, 10]), (Name, &[2, 5]), (Str, &[3, 6, 8]), (Type, &[11]), (Comment, &[4, 7]),
            (Bad, &[12])],
        "lua" => &[(Keyword, &[5]), (Type, &[13, 14, 15]), (Name, &[20]), (Str, &[6, 7, 8, 12]), (Number, &[4]),
            (Comment, &[1, 2, 3]), (Special, &[9])],
        "makefile" => &[(Name, &[5]), (Type, &[3]), (Comment, &[1]), (Special, &[2]), (Bad, &[9])],
        "nim" => &[(Keyword, &[8]), (Name, &[11, 12]), (Str, &[6, 7, 9, 10, 13]), (Number, &[5]),
            (Comment, &[1, 2, 3, 4]), (Bad, &[14])],
        "pascal" => &[(Keyword, &[9]), (Str, &[10, 11, 12, 15]), (Number, &[7, 8]), (Comment, &[2, 3, 4]),
            (Special, &[5, 6, 14])],
        "perl" => &[(Keyword, &[5]), (Type, &[12, 13, 14, 15, 43, 54, 55, 57, 61, 62, 64, 65, 66]),
            (Str, &[6, 7, 17, 18, 19, 20, 23, 24, 25, 26, 27, 28, 29, 30, 44]), (Number, &[4]),
            (Comment, &[2, 3, 21, 31]), (Special, &[9, 22, 40, 41, 42]), (Bad, &[1])],
        "powershell" => &[(Keyword, &[8]), (Type, &[5]), (Name, &[9, 10, 11]), (Str, &[2, 3, 14, 15]), (Number, &[4]),
            (Comment, &[1, 13, 16])],
        "props" => &[(Name, &[5]), (Keyword, &[2]), (Special, &[4]), (Comment, &[1])],
        "python" => &[(Keyword, &[5]), (Type, &[14]), (Name, &[8, 9]), (Str, &[3, 4, 6, 7, 13, 16, 17, 18, 19]),
            (Number, &[2]), (Comment, &[1, 12]), (Special, &[15])],
        "r" => &[(Keyword, &[2]), (Type, &[3, 4]), (Str, &[6, 7, 13, 14]), (Name, &[12, 15]), (Number, &[5]),
            (Comment, &[1]), (Special, &[10, 11])],
        "ruby" => &[(Keyword, &[5, 29]), (Type, &[13, 15, 16, 17]), (Name, &[8, 9, 14]),
            (Str, &[6, 7, 12, 18, 21, 22, 23, 24, 25, 26, 27, 28, 41, 42, 43, 44]), (Number, &[4]),
            (Comment, &[2, 3, 19]), (Special, &[20]), (Bad, &[1])],
        "rust" => &[(Keyword, &[6]), (Type, &[7, 8, 9, 10, 11, 12]), (Name, &[19]),
            (Str, &[13, 14, 15, 21, 22, 23, 24, 25]), (Number, &[5]), (Comment, &[1, 2, 3, 4]), (Special, &[18]),
            (Bad, &[20])],
        "sql" => &[(Keyword, &[5]), (Type, &[16]), (Name, &[23]), (Str, &[6, 7]), (Number, &[4]),
            (Comment, &[1, 2, 3, 13, 15, 17, 18]), (Special, &[8, 9])],
        "toml" => &[(Name, &[6]), (Keyword, &[3]), (Type, &[5]), (Str, &[9, 10, 11, 12, 15]), (Special, &[13]),
            (Number, &[4, 14]), (Comment, &[1]), (Bad, &[7])],
        "vb" => &[(Keyword, &[3]), (Type, &[10, 11, 12]), (Str, &[4, 9]), (Number, &[2, 8, 17, 18]),
            (Comment, &[1, 19, 20, 21, 22]), (Special, &[5]), (Name, &[15])],
        "yaml" => &[(Name, &[2]), (Keyword, &[3]), (Number, &[4]), (Type, &[5]), (Special, &[6]), (Str, &[7]),
            (Comment, &[1]), (Bad, &[8])],
        "zig" => &[(Keyword, &[13, 14, 15]), (Type, &[16]), (Name, &[11, 12]), (Str, &[6, 7, 8, 17, 18]),
            (Special, &[9]), (Number, &[4]), (Comment, &[1, 2, 3])],
        _ => &[],
    }
}

/// What can come after `<!`. Anything else would look like a mistake.
const SGML: (usize, &str) = (5, "ATTLIST DOCTYPE ELEMENT ENTITY NOTATION PUBLIC SYSTEM doctype");

/// Otherwise the parts of code that `#if` leaves out look different, which takes time to find out.
const PREPROCESSOR: (&str, &str) = ("lexer.cpp.track.preprocessor", "0");
const TRIPLE_QUOTES: (&str, &str) = ("lexer.cpp.triplequoted.strings", "1");
const BACKQUOTES: &str = "lexer.cpp.backquoted.strings";

const C_LIKE: &[(&str, &str)] = &[PREPROCESSOR];
const TRIPLE: &[(&str, &str)] = &[PREPROCESSOR, TRIPLE_QUOTES];
/// A dollar sign comes before a string there, not in a name.
const C_SHARP: &[(&str, &str)] = &[PREPROCESSOR, TRIPLE_QUOTES, ("lexer.cpp.allow.dollars", "0")];
/// Only the word after a hash belongs to it, since that isn't a line for a preprocessor but a name, such as `#count`.
const HASH_WORDS: (&str, &str) = ("styling.within.preprocessor", "1");
const SWIFT: &[(&str, &str)] = &[PREPROCESSOR, TRIPLE_QUOTES, HASH_WORDS];
const GO: &[(&str, &str)] = &[PREPROCESSOR, (BACKQUOTES, "1")];
/// With code inside of strings.
const SCRIPT: &[(&str, &str)] = &[PREPROCESSOR, HASH_WORDS, (BACKQUOTES, "2")];

const NONE: Language =
    Language { name: "", lexer: "", ends: &[], names: &[], programs: &[], words: &[], options: &[], tabs: false };

/// In the order of the list.
pub static LANGUAGES: &[Language] = &[
    Language {
        name: "Batch",
        lexer: "batch",
        ends: &["bat", "cmd"],
        words: &[
            (0, "assoc aux break call cd chdir choice cls cmdextversion color com1 copy defined del dir \
                disabledelayedexpansion disableextensions do echo else enabledelayedexpansion enableextensions \
                endlocal equ erase errorlevel exist exit for ftype geq goto gtr if in leq lss md mkdir mklink move \
                neq not nul path pause popd prompt pushd rd rem ren rename rmdir set setlocal shift start time \
                title type ver verify vol"),
        ],
        ..NONE
    },
    Language {
        name: "C",
        lexer: "cpp",
        ends: &["c"],
        words: &[
            (0, "auto break case const continue default do else enum extern for goto if inline register restrict \
                return sizeof static struct switch typedef union volatile while _Alignas _Alignof _Atomic _Generic \
                _Noreturn _Static_assert _Thread_local true false NULL nullptr constexpr static_assert typeof"),
            (1, "bool char double float int long short signed unsigned void _Bool _Complex FILE int8_t int16_t \
                int32_t int64_t intptr_t ptrdiff_t size_t ssize_t time_t uint8_t uint16_t uint32_t uint64_t \
                uintptr_t va_list wchar_t"),
        ],
        options: C_LIKE,
        ..NONE
    },
    Language {
        name: "C#",
        lexer: "cpp",
        ends: &["cs", "csx"],
        words: &[
            (0, "abstract add alias and as async await base break case catch checked class const continue default \
                delegate do else enum event explicit extern false finally fixed for foreach from get global goto \
                group if implicit in init interface internal into is join let lock managed nameof namespace new not \
                null operator or orderby out override params partial private protected public readonly record ref \
                remove required return scoped sealed select set sizeof stackalloc static struct switch this throw \
                true try typeof unchecked unmanaged unsafe using value var virtual volatile when where while with \
                yield"),
            (1, "bool byte char decimal double dynamic float int long nint nuint object sbyte short string uint \
                ulong ushort void Action Console DateTime Dictionary Exception Func Guid IEnumerable List Math \
                Regex StringBuilder Task TimeSpan"),
        ],
        options: C_SHARP,
        ..NONE
    },
    Language {
        name: "C++",
        lexer: "cpp",
        ends: &["cpp", "cc", "cxx", "h", "hh", "hpp", "hxx", "ino", "inl", "ipp", "ixx"],
        words: &[
            (0, "alignas alignof and and_eq asm auto bitand bitor break case catch class co_await co_return co_yield \
                compl concept const const_cast consteval constexpr constinit continue decltype default delete do \
                dynamic_cast else enum explicit export extern false final for friend goto if import inline module \
                mutable namespace new noexcept not not_eq nullptr operator or or_eq override private protected \
                public register reinterpret_cast requires return sizeof static static_assert static_cast struct \
                switch template this thread_local throw true try typedef typeid typename union using virtual \
                volatile while xor xor_eq NULL"),
            (1, "bool char char8_t char16_t char32_t double float int long short signed unsigned void wchar_t FILE \
                int8_t int16_t int32_t int64_t intptr_t ptrdiff_t size_t ssize_t uint8_t uint16_t uint32_t uint64_t \
                uintptr_t array deque function list map optional pair set shared_ptr span string string_view tuple \
                unique_ptr unordered_map unordered_set variant vector weak_ptr"),
        ],
        options: C_LIKE,
        ..NONE
    },
    Language {
        name: "CMake",
        lexer: "cmake",
        ends: &["cmake"],
        names: &["cmakelists.txt"],
        words: &[
            (0, "add_compile_definitions add_compile_options add_custom_command add_custom_target add_dependencies \
                add_executable add_library add_subdirectory add_test break cmake_minimum_required \
                cmake_parse_arguments configure_file continue else elseif enable_language enable_testing endforeach \
                endfunction endif endmacro endwhile execute_process file find_file find_library find_package \
                find_path find_program foreach function get_cmake_property get_directory_property \
                get_filename_component get_property get_target_property if include include_directories install \
                link_directories link_libraries list macro mark_as_advanced math message option project return \
                separate_arguments set set_property set_target_properties source_group string \
                target_compile_definitions target_compile_features target_compile_options \
                target_include_directories target_link_libraries target_link_options target_precompile_headers \
                target_sources unset while"),
        ],
        ..NONE
    },
    Language {
        name: "CSS",
        lexer: "css",
        ends: &["css"],
        ..NONE
    },
    Language {
        name: "Dart",
        lexer: "dart",
        ends: &["dart"],
        programs: &["dart"],
        words: &[
            (0, "abstract as assert async await base break case catch class const continue covariant default \
                deferred do else enum export extends extension external factory false final finally for get hide if \
                implements import in interface is late library mixin new null of on operator part required rethrow \
                return sealed set show static super switch sync this throw true try typedef var when while with \
                yield"),
            (3, "bool double dynamic int num void Function Future Iterable List Map Never Null Object Record Set \
                Stream String Symbol"),
        ],
        ..NONE
    },
    Language {
        name: "Diff",
        lexer: "diff",
        ends: &["diff", "patch"],
        ..NONE
    },
    Language {
        name: "Dockerfile",
        lexer: "bash",
        ends: &["dockerfile"],
        names: &["dockerfile", "containerfile"],
        words: &[
            (0, "ADD ARG AS CMD COPY ENTRYPOINT ENV EXPOSE FROM HEALTHCHECK LABEL MAINTAINER ONBUILD RUN SHELL \
                STOPSIGNAL USER VOLUME WORKDIR"),
        ],
        ..NONE
    },
    Language {
        name: "GLSL",
        lexer: "cpp",
        ends: &["glsl", "vert", "frag", "comp", "geom", "tesc", "tese"],
        words: &[
            (0, "break buffer case centroid const continue default discard do else false flat for highp if in inout \
                invariant layout lowp mediump noperspective out precision readonly return shared smooth struct \
                switch true uniform varying volatile while writeonly attribute coherent restrict sample patch"),
            (1, "bool bvec2 bvec3 bvec4 double float int ivec2 ivec3 ivec4 mat2 mat3 mat4 sampler2D sampler2DArray \
                sampler2DShadow sampler3D samplerCube uint uvec2 uvec3 uvec4 vec2 vec3 vec4 void"),
        ],
        options: C_LIKE,
        ..NONE
    },
    Language {
        name: "Go",
        lexer: "cpp",
        ends: &["go"],
        words: &[
            (0, "break case chan const continue default defer else fallthrough false for func go goto if import \
                interface iota map nil package range return select struct switch true type var"),
            (1, "any bool byte comparable complex64 complex128 error float32 float64 int int8 int16 int32 int64 rune \
                string uint uint8 uint16 uint32 uint64 uintptr append cap clear close complex copy delete imag len \
                make max min new panic print println real recover"),
        ],
        options: GO,
        tabs: true,
        ..NONE
    },
    Language {
        name: "Groovy",
        lexer: "cpp",
        ends: &["groovy", "gradle"],
        names: &["jenkinsfile"],
        programs: &["groovy"],
        words: &[
            (0, "abstract as assert break case catch class const continue def default do else enum extends false \
                final finally for goto if implements import in instanceof interface native new null package private \
                protected public return static strictfp super switch synchronized this throw throws trait transient \
                true try var volatile while"),
            (1, "boolean byte char double float int long short void Boolean Closure Integer List Map Object String"),
        ],
        options: TRIPLE,
        ..NONE
    },
    Language {
        name: "Haskell",
        lexer: "haskell",
        ends: &["hs"],
        programs: &["runhaskell", "runghc"],
        words: &[
            (0, "case class data default deriving do else family forall foreign if import in infix infixl infixr \
                instance let mdo module newtype of proc qualified rec then type where"),
        ],
        ..NONE
    },
    Language {
        name: "HLSL",
        lexer: "cpp",
        ends: &["hlsl", "fx", "hlsli"],
        words: &[
            (0, "break case cbuffer centroid compile const continue default discard do else extern false for \
                groupshared if in inline inout linear namespace nointerpolation noperspective out packoffset pass \
                precise register return row_major column_major sample shared snorm static struct switch tbuffer \
                technique technique10 technique11 true typedef uniform unorm volatile while"),
            (1, "bool bool2 bool3 bool4 double float float2 float3 float3x3 float4 float4x4 half half2 half3 half4 \
                int int2 int3 int4 matrix min16float uint uint2 uint3 uint4 vector void Buffer ByteAddressBuffer \
                RWBuffer RWByteAddressBuffer RWStructuredBuffer RWTexture2D SamplerState StructuredBuffer Texture1D \
                Texture2D Texture2DArray Texture3D TextureCube"),
        ],
        options: C_LIKE,
        ..NONE
    },
    Language {
        name: "HTML",
        lexer: "hypertext",
        ends: &["html", "htm", "xhtml", "cshtml", "jsp", "aspx"],
        words: &[
            (1, "async await break case catch class const continue debugger default delete do else export extends \
                false finally for from function get if import in instanceof let new null of return set static super \
                switch this throw true try typeof undefined var void while with yield"),
            (4, "abstract and array as bool break callable case catch class clone const continue declare default do \
                echo else elseif empty enddeclare endfor endforeach endif endswitch endwhile enum exit extends \
                false final finally float fn for foreach function global goto if implements include include_once \
                instanceof insteadof int interface isset list match mixed namespace never new null or parent print \
                private protected public readonly require require_once return self static string switch throw trait \
                true try unset use var void while xor yield"),
            SGML,
        ],
        ..NONE
    },
    Language {
        name: "INI",
        lexer: "props",
        ends: &["ini", "cfg", "conf", "properties", "inf", "reg"],
        names: &[".editorconfig", ".gitconfig", ".gitmodules", ".env", ".npmrc", ".flake8"],
        ..NONE
    },
    Language {
        name: "Java",
        lexer: "cpp",
        ends: &["java"],
        words: &[
            (0, "abstract assert break case catch class const continue default do else enum exports extends false \
                final finally for goto if implements import instanceof interface module native new null opens \
                package permits private protected public record requires return sealed static strictfp super switch \
                synchronized this throw throws transient true try var volatile when while with yield"),
            (1, "boolean byte char double float int long short void ArrayList Boolean Character Double Exception \
                HashMap Integer List Long Map Math Object Optional Override Set String StringBuilder System Thread"),
        ],
        options: TRIPLE,
        ..NONE
    },
    Language {
        name: "JavaScript",
        lexer: "cpp",
        ends: &["js", "mjs", "cjs", "jsx", "json5"],
        programs: &["node", "nodejs"],
        words: &[
            (0, "async await break case catch class const continue debugger default delete do else export extends \
                false finally for from function get if import in instanceof let new null of return set static super \
                switch this throw true try typeof undefined var void while with yield"),
            (1, "Array BigInt Boolean Date Error Function JSON Map Math NaN Number Object Promise Proxy Reflect \
                RegExp Set String Symbol WeakMap WeakSet console document globalThis module process require window"),
        ],
        options: SCRIPT,
        ..NONE
    },
    Language {
        name: "JSON",
        lexer: "json",
        ends: &["json", "jsonc", "geojson", "webmanifest", "ipynb"],
        names: &[".babelrc", ".eslintrc", ".prettierrc", "composer.lock"],
        words: &[
            (0, "true false null"),
        ],
        options: &[("lexer.json.allow.comments", "1"), ("lexer.json.escape.sequence", "1")],
        ..NONE
    },
    Language {
        name: "Julia",
        lexer: "julia",
        ends: &["jl"],
        programs: &["julia"],
        words: &[
            (0, "abstract baremodule begin break catch const continue do else elseif end export finally for function \
                global if import in isa let local macro module mutable primitive public quote return struct try \
                type using where while"),
            (1, "AbstractArray AbstractFloat AbstractString Any Array Bool Char Complex Dict Float16 Float32 Float64 \
                Function Int Int8 Int16 Int32 Int64 Int128 Integer Matrix Nothing Number Rational Real Set String \
                Symbol Tuple Type UInt UInt8 UInt16 UInt32 UInt64 UInt128 Union Vector"),
            (2, "true false nothing missing Inf NaN pi"),
        ],
        ..NONE
    },
    Language {
        name: "Kotlin",
        lexer: "cpp",
        ends: &["kt", "kts"],
        programs: &["kotlin"],
        words: &[
            (0, "abstract actual annotation as break by catch class companion const constructor continue crossinline \
                data do else enum expect external false final finally for fun get if import in infix init inline \
                inner interface internal is lateinit noinline null object open operator out override package \
                private protected public reified return sealed set super suspend tailrec this throw true try \
                typealias typeof val value var vararg when where while"),
            (1, "Any Array Boolean Byte Char Double Float Int List Long Map MutableList MutableMap MutableSet \
                Nothing Pair Sequence Set Short String UInt ULong Unit"),
        ],
        options: TRIPLE,
        ..NONE
    },
    Language {
        name: "LaTeX",
        lexer: "latex",
        ends: &["tex", "sty", "cls", "ltx"],
        ..NONE
    },
    Language {
        name: "Less",
        lexer: "css",
        ends: &["less"],
        options: &[("lexer.css.less.language", "1")],
        ..NONE
    },
    Language {
        name: "Lua",
        lexer: "lua",
        ends: &["lua"],
        programs: &["lua", "luajit"],
        words: &[
            (0, "and break do else elseif end false for function goto if in local nil not or repeat return then true \
                until while"),
            (1, "_ENV _G _VERSION assert collectgarbage dofile error getmetatable ipairs load loadfile next pairs \
                pcall print rawequal rawget rawlen rawset require select self setmetatable tonumber tostring type \
                xpcall coroutine debug io math os package string table utf8"),
        ],
        ..NONE
    },
    Language {
        name: "Makefile",
        lexer: "makefile",
        ends: &["mk", "mak"],
        names: &["makefile", "gnumakefile"],
        programs: &["make"],
        words: &[
            (0, "define else endef endif export ifdef ifeq ifndef ifneq include override private undefine unexport \
                vpath"),
        ],
        tabs: true,
        ..NONE
    },
    Language {
        name: "Nim",
        lexer: "nim",
        ends: &["nim", "nims"],
        programs: &["nim"],
        words: &[
            (0, "addr and as asm bind block break case cast concept const continue converter defer discard distinct \
                div do elif else end enum except export false finally for from func if import in include interface \
                is isnot iterator let macro method mixin mod nil not notin object of or out proc ptr raise ref \
                return shl shr static template true try tuple type using var when while xor yield"),
        ],
        ..NONE
    },
    Language {
        name: "Objective-C",
        lexer: "cpp",
        ends: &["m", "mm"],
        words: &[
            (0, "auto break case const continue default do else enum extern for goto if inline register restrict \
                return sizeof static struct switch typedef union volatile while _Alignas _Alignof _Atomic _Generic \
                _Noreturn _Static_assert _Thread_local true false NULL nullptr constexpr static_assert typeof \
                @autoreleasepool @catch @class @dynamic @encode @end @finally @implementation @import @interface \
                @optional @private @property @protected @protocol @public @required @selector @synchronized \
                @synthesize @throw @try assign atomic copy id in nil NO nonatomic readonly readwrite retain self \
                strong super weak YES"),
            (1, "bool char double float int long short signed unsigned void _Bool _Complex FILE int8_t int16_t \
                int32_t int64_t intptr_t ptrdiff_t size_t ssize_t time_t uint8_t uint16_t uint32_t uint64_t \
                uintptr_t va_list wchar_t BOOL CGFloat CGRect IBAction IBOutlet NSArray NSDictionary NSError \
                NSInteger NSMutableArray NSMutableDictionary NSNumber NSObject NSString NSUInteger SEL instancetype"),
        ],
        options: C_LIKE,
        ..NONE
    },
    Language {
        name: "Pascal",
        lexer: "pascal",
        ends: &["pas", "pp", "dpr", "lpr", "dpk"],
        words: &[
            (0, "absolute abstract and array as asm begin boolean break byte case cardinal char class const \
                constructor continue destructor dispinterface div do double downto else end except exit exports \
                extended external false file final finalization finally for forward function goto helper if \
                implementation implements in inherited initialization inline integer int64 interface is label \
                library longint mod nil not object of on operator or out overload override packed pointer private \
                procedure program property protected public published raise read real record reintroduce repeat \
                resourcestring result sealed self set shl shortint shr single smallint static strict string then \
                threadvar to true try type unit until uses var virtual while widestring with word write xor"),
        ],
        ..NONE
    },
    Language {
        name: "Perl",
        lexer: "perl",
        ends: &["pl", "pm"],
        programs: &["perl"],
        words: &[
            (0, "abs accept and atan2 bind binmode bless caller chdir chmod chomp chop chown chr close closedir cmp \
                connect continue cos crypt default defined delete die do each else elsif eof eq eval exec exists \
                exit exp fcntl fileno flock for foreach fork format ge given glob gmtime goto grep gt hex if index \
                int ioctl join keys kill last lc lcfirst le length listen local localtime log lstat lt map mkdir my \
                ne next no not oct open opendir or ord our pack package pipe pop pos print printf push qr quotemeta \
                rand read readdir readline readlink redo ref rename require reset return reverse rewinddir rindex \
                rmdir say scalar seek select shift sin sleep sort splice split sprintf sqrt srand stat state sub \
                substr symlink system tell tie time times truncate uc ucfirst umask undef unless unlink unpack \
                unshift untie until use utime values vec wait waitpid wantarray warn when while write x xor __END__ \
                __FILE__ __LINE__ __PACKAGE__"),
        ],
        ..NONE
    },
    Language {
        name: "PHP",
        lexer: "hypertext",
        ends: &["php", "phtml", "php5"],
        programs: &["php"],
        words: &[
            (1, "async await break case catch class const continue debugger default delete do else export extends \
                false finally for from function get if import in instanceof let new null of return set static super \
                switch this throw true try typeof undefined var void while with yield"),
            (4, "abstract and array as bool break callable case catch class clone const continue declare default do \
                echo else elseif empty enddeclare endfor endforeach endif endswitch endwhile enum exit extends \
                false final finally float fn for foreach function global goto if implements include include_once \
                instanceof insteadof int interface isset list match mixed namespace never new null or parent print \
                private protected public readonly require require_once return self static string switch throw trait \
                true try unset use var void while xor yield"),
            SGML,
        ],
        ..NONE
    },
    Language {
        name: "PowerShell",
        lexer: "powershell",
        ends: &["ps1", "psm1", "psd1"],
        programs: &["pwsh", "powershell"],
        words: &[
            (0, "begin break catch class continue data do dynamicparam else elseif end enum exit filter finally for \
                foreach from function hidden if in inlinescript param process return static switch throw trap try \
                until using while workflow"),
            (1, "add-content add-member add-type clear-content compare-object convertfrom-json convertto-html \
                convertto-json copy-item export-csv foreach-object format-list format-table get-childitem \
                get-command get-content get-credential get-date get-item get-itemproperty get-location get-member \
                get-process get-random get-service group-object import-csv import-module invoke-command \
                invoke-expression invoke-restmethod invoke-webrequest join-path measure-object move-item new-item \
                new-object new-itemproperty out-file out-null out-string read-host remove-item remove-variable \
                rename-item resolve-path select-object select-string set-content set-executionpolicy set-item \
                set-itemproperty set-location set-strictmode set-variable sort-object split-path start-job \
                start-process start-sleep stop-process stop-service tee-object test-connection test-path \
                where-object write-debug write-error write-host write-output write-progress write-verbose \
                write-warning"),
        ],
        ..NONE
    },
    Language {
        name: "Protobuf",
        lexer: "cpp",
        ends: &["proto"],
        words: &[
            (0, "edition enum extend extensions false group import inf map max message nan oneof option optional \
                package public repeated required reserved returns rpc service stream syntax to true weak"),
            (1, "bool bytes double fixed32 fixed64 float int32 int64 sfixed32 sfixed64 sint32 sint64 string uint32 \
                uint64"),
        ],
        options: C_LIKE,
        ..NONE
    },
    Language {
        name: "Python",
        lexer: "python",
        ends: &["py", "pyw", "pyi", "pyx"],
        names: &["sconstruct", "wscript"],
        programs: &["python", "pypy", "ipython"],
        words: &[
            (0, "False None True and as assert async await break case class continue def del elif else except \
                finally for from global if import in is lambda match nonlocal not or pass raise return try while \
                with yield"),
            (1, "__name__ abs all any bool breakpoint bytearray bytes callable chr classmethod cls complex dict dir \
                divmod enumerate eval exec filter float format frozenset getattr globals hasattr hash help hex id \
                input int isinstance issubclass iter len list locals map max memoryview min next object oct open \
                ord pow print property range repr reversed round self set setattr slice sorted staticmethod str sum \
                super tuple type vars zip AttributeError Exception FileNotFoundError ImportError IndexError \
                KeyError NotImplementedError OSError RuntimeError StopIteration TypeError ValueError"),
        ],
        ..NONE
    },
    Language {
        name: "R",
        lexer: "r",
        ends: &["r"],
        programs: &["rscript"],
        words: &[
            (0, "break else FALSE for function if in Inf NA NA_character_ NA_integer_ NA_real_ NaN next NULL repeat \
                return TRUE while"),
            (1, "abs apply as.character as.data.frame as.factor as.integer as.numeric c cat cbind character colnames \
                data.frame dim do.call exists factor file.path grepl gsub head integer is.na is.null lapply length \
                levels library list logical mapply matrix max mean merge min names nchar ncol nrow numeric order \
                paste paste0 plot print quantile range rbind read.csv rep require rev round rownames sapply sd seq \
                seq_along set.seed setwd sort source split sprintf stop str strsplit sub subset sum summary table \
                tail tapply tolower toupper tryCatch unique unlist vapply var vector warning which with write.csv"),
        ],
        ..NONE
    },
    Language {
        name: "Ruby",
        lexer: "ruby",
        ends: &["rb", "rake", "gemspec", "ru"],
        names: &["gemfile", "rakefile", "vagrantfile", "podfile", "brewfile"],
        programs: &["ruby"],
        words: &[
            (0, "__FILE__ __LINE__ alias and attr_accessor attr_reader attr_writer begin BEGIN break case class def \
                defined? do else elsif end END ensure extend false for if in include lambda loop module next nil \
                not or prepend private proc protected public raise redo require require_relative rescue retry \
                return self super then true undef unless until when while yield"),
        ],
        ..NONE
    },
    Language {
        name: "Rust",
        lexer: "rust",
        ends: &["rs"],
        words: &[
            (0, "as async await break const continue crate dyn else enum extern false fn for if impl in let loop \
                macro_rules match mod move mut pub raw ref return self static struct super trait true try type \
                union unsafe use where while yield"),
            (1, "bool char f32 f64 i8 i16 i32 i64 i128 isize str u8 u16 u32 u64 u128 usize Self Arc Box BTreeMap \
                BTreeSet Cell Clone Copy Cow Debug Default Display Drop Eq Err Fn FnMut FnOnce From Hash HashMap \
                HashSet Into Iterator Mutex None Ok Option Ord PartialEq PartialOrd Path PathBuf Rc RefCell Result \
                Send Some String Sync ToString Vec"),
        ],
        ..NONE
    },
    Language {
        name: "Scala",
        lexer: "cpp",
        ends: &["scala", "sc", "sbt"],
        programs: &["scala"],
        words: &[
            (0, "abstract case catch class def derives do else end enum export extends extension false final finally \
                for forSome given if implicit import inline lazy match new null object opaque open override package \
                private protected return sealed super then this throw trait transparent true try type using val var \
                while with yield"),
            (1, "Any AnyRef AnyVal Array Boolean Byte Char Double Either Float Future Int Iterator Left List Long \
                Map None Nothing Null Option Right Seq Set Short Some String Unit Vector"),
        ],
        options: TRIPLE,
        ..NONE
    },
    Language {
        name: "SCSS",
        lexer: "css",
        ends: &["scss"],
        options: &[("lexer.css.scss.language", "1")],
        ..NONE
    },
    Language {
        name: "Shell",
        lexer: "bash",
        ends: &["sh", "bash", "zsh", "ksh"],
        names: &[
            ".bashrc", ".bash_profile", ".bash_aliases", ".bash_logout", ".profile", ".zshrc", ".zprofile", ".zshenv",
            "pkgbuild",
        ],
        programs: &["sh", "bash", "zsh", "ksh", "dash", "ash"],
        words: &[
            (0, "alias bg bind break builtin case cd command continue coproc declare disown do done echo elif else \
                enable esac eval exec exit export false fc fg fi for function getopts hash help history if in jobs \
                kill let local logout mapfile popd printf pushd pwd read readarray readonly return select set shift \
                shopt source test then time times trap true type typeset ulimit umask unalias unset until wait \
                while"),
        ],
        ..NONE
    },
    Language {
        name: "SQL",
        lexer: "sql",
        ends: &["sql", "ddl", "dml"],
        words: &[
            (0, "action add after all alter analyze and any as asc authorization autoincrement auto_increment backup \
                before begin between by cascade case cast check close collate column commit concurrently conflict \
                constraint create cross cube current current_date current_time current_timestamp cursor database \
                declare default deferrable delete desc distinct do drop each else elsif end engine escape except \
                exec execute exists explain false fetch filter first following for foreign from full function go \
                grant group grouping having if ignore ilike immediate in index inner insert instead intersect into \
                is isolation join key language last lateral left level like limit materialized merge minus natural \
                next no not nothing null nulls of off offset on only open or order outer over partition pivot plan \
                pragma preceding primary print privileges procedure raise range read recursive references release \
                rename replace restrict return returning returns revoke right role rollback rollup row rows \
                savepoint schema select sequence set show some start table temp temporary then to top transaction \
                trigger true truncate unbounded union unique unlogged unpivot update use using vacuum values view \
                when where while window with without work"),
            (1, "bigint binary bit blob bool boolean bytea char character clob date datetime datetime2 decimal \
                double enum float int integer interval json jsonb long longtext mediumint mediumtext money nchar \
                ntext number numeric nvarchar precision real serial smalldatetime smallint smallmoney text time \
                timestamp timestamptz tinyint tinytext uniqueidentifier uuid varbinary varchar varchar2 varying xml \
                year"),
        ],
        options: &[("lexer.sql.backticks.identifier", "1")],
        ..NONE
    },
    Language {
        name: "Svelte",
        lexer: "hypertext",
        ends: &["svelte"],
        words: &[
            (1, "any as async await break case catch class const continue debugger default delete do else enum \
                export extends false finally for from function get if implements import in instanceof interface \
                keyof let new null of package private protected public readonly return satisfies set static super \
                switch this throw true try type typeof undefined var void while with yield"),
            SGML,
        ],
        ..NONE
    },
    Language {
        name: "Swift",
        lexer: "cpp",
        ends: &["swift"],
        programs: &["swift"],
        words: &[
            (0, "actor any as associatedtype async await break case catch class continue convenience default defer \
                deinit didSet do dynamic else enum extension fallthrough false fileprivate final for func get guard \
                if import in indirect infix init inout internal is isolated lazy let macro mutating nil nonisolated \
                nonmutating open operator optional override postfix precedencegroup prefix private protocol public \
                repeat required rethrows return self set some static struct subscript super switch throw throws \
                true try typealias unowned var weak where while willSet"),
            (1, "Any AnyObject Array Bool Character Codable Data Date Dictionary Double Error Float Hashable \
                Identifiable Int Int8 Int16 Int32 Int64 Never Optional Result Self Set String UInt UInt8 UInt16 \
                UInt32 UInt64 URL UUID Void"),
        ],
        options: SWIFT,
        ..NONE
    },
    Language {
        name: "TOML",
        lexer: "toml",
        ends: &["toml"],
        names: &["cargo.lock", "poetry.lock", "pipfile", "uv.lock"],
        words: &[
            (0, "true false inf nan"),
        ],
        ..NONE
    },
    Language {
        name: "TypeScript",
        lexer: "cpp",
        ends: &["ts", "mts", "cts", "tsx"],
        programs: &["deno", "bun", "tsx"],
        words: &[
            (0, "any as async await break case catch class const continue debugger default delete do else enum \
                export extends false finally for from function get if implements import in instanceof interface \
                keyof let new null of package private protected public readonly return satisfies set static super \
                switch this throw true try type typeof undefined var void while with yield abstract asserts declare \
                infer is module namespace override unique"),
            (1, "Array BigInt Boolean Date Error Function JSON Map Math NaN Number Object Omit Partial Pick Promise \
                Proxy Readonly Record Reflect RegExp Required Set String Symbol WeakMap WeakSet bigint boolean \
                console document globalThis never number object process string symbol unknown window"),
        ],
        options: SCRIPT,
        ..NONE
    },
    Language {
        name: "Visual Basic",
        lexer: "vb",
        ends: &["vb", "vbs", "bas", "frm", "vba"],
        words: &[
            (0, "addhandler addressof and andalso as boolean byref byte byval call case catch cbool cbyte cchar \
                cdate cdbl cdec char cint class clng cobj const continue csng cstr ctype date decimal declare \
                default delegate dim directcast do double each else elseif end endif enum erase error event exit \
                false finally for friend function get gettype global gosub goto handles if implements imports in \
                inherits integer interface is isnot let lib like long loop me mod module mustinherit mustoverride \
                mybase myclass namespace narrowing new next not nothing notinheritable notoverridable object of on \
                operator option optional or orelse overloads overridable overrides paramarray partial preserve \
                private property protected public raiseevent readonly redim rem removehandler resume return sbyte \
                select set shadows shared short single static step stop string structure sub synclock then throw to \
                true try trycast typeof uinteger ulong until ushort using variant wend when while widening with \
                withevents writeonly xor"),
        ],
        ..NONE
    },
    Language {
        name: "Vue",
        lexer: "hypertext",
        ends: &["vue"],
        words: &[
            (1, "any as async await break case catch class const continue debugger default delete do else enum \
                export extends false finally for from function get if implements import in instanceof interface \
                keyof let new null of package private protected public readonly return satisfies set static super \
                switch this throw true try type typeof undefined var void while with yield"),
            SGML,
        ],
        ..NONE
    },
    Language {
        name: "XML",
        lexer: "xml",
        ends: &[
            "xml", "svg", "xsd", "xsl", "xslt", "xaml", "axaml", "csproj", "vbproj", "fsproj", "vcxproj", "props",
            "targets", "plist", "resx", "config", "nuspec", "rss", "atom", "kml", "gpx", "storyboard", "xib", "wsdl",
            "manifest",
        ],
        words: &[SGML],
        ..NONE
    },
    Language {
        name: "YAML",
        lexer: "yaml",
        ends: &["yml", "yaml"],
        names: &[".clang-format", ".clang-tidy", ".clangd"],
        words: &[
            (0, "true false null yes no on off True False Null TRUE FALSE NULL ~"),
        ],
        ..NONE
    },
    Language {
        name: "Zig",
        lexer: "zig",
        ends: &["zig", "zon"],
        words: &[
            (0, "addrspace align allowzero and anyframe asm break callconv catch comptime const continue defer else \
                enum errdefer error export extern false fn for if inline linksection noalias noinline nosuspend \
                null opaque or orelse packed pub resume return struct suspend switch test threadlocal true try \
                undefined union unreachable usingnamespace var volatile while"),
            (3, "anyerror anyopaque anytype bool c_char c_int c_long c_uint c_ulong comptime_float comptime_int f16 \
                f32 f64 f128 i8 i16 i32 i64 i128 isize noreturn type u8 u16 u32 u64 u128 usize void"),
        ],
        ..NONE
    },
];
