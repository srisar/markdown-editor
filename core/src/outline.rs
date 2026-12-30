//! The parts of a document that have a name: headings of markdown, and functions, classes and the like in code.
use pulldown_cmark::{Event, Parser, Tag, TagEnd};

use crate::languages::Language;
use crate::model::Syntax;

/// Something to go to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    /// How many others it is inside of.
    pub depth: usize,
    /// Where it starts, in bytes.
    pub at: usize,
}

/// Longer names are cut off.
const LONGEST: usize = 120;
/// Files with more places than this get only the first ones.
pub const MOST: usize = 20_000;
/// How far below a line to look for the end of what a function takes, in bytes.
const FAR: usize = 2_000;

/// The headings of markdown.
pub fn headings(source: &str, syntax: Syntax) -> Vec<Place> {
    let mut found: Vec<(usize, Option<Place>)> = Vec::new();
    let mut open: Option<(usize, usize, String)> = None;
    for (event, range) in Parser::new_ext(source, syntax.options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { level, .. }) => open = Some((level as usize, range.start, String::new())),
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, at, text)) = open.take()
                    && let Some(name) = tidy(&text)
                {
                    found.push((level, Some(Place { name, depth: 0, at })));
                }
            }
            Event::Text(text) | Event::Code(text) | Event::InlineMath(text) | Event::DisplayMath(text) => {
                if let Some((.., heading)) = &mut open {
                    *heading += &text;
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some((.., heading)) = &mut open {
                    heading.push(' ');
                }
            }
            _ => {}
        }
        if found.len() == MOST {
            break;
        }
    }
    nested(found)
}

/// One line with single spaces, or nothing if there is no text.
fn tidy(text: &str) -> Option<String> {
    let name = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let end = name.char_indices().nth(LONGEST);
    let name = end.map_or(name.clone(), |(end, _)| format!("{}…", &name[..end]));
    (!name.is_empty()).then_some(name)
}

/// Finds out what is inside of what: each is in the one before it that is further out. Headings can leave out levels,
/// and code can be indented by any width. Without a place, something is over.
fn nested(found: Vec<(usize, Option<Place>)>) -> Vec<Place> {
    let mut outer: Vec<usize> = Vec::new();
    let nest = |(level, place): (usize, Option<Place>)| {
        while outer.last().is_some_and(|last| *last >= level) {
            outer.pop();
        }
        let place = Place { depth: outer.len(), ..place? };
        outer.push(level);
        Some(place)
    };
    found.into_iter().filter_map(nest).collect()
}

/// How functions are written that no word announces, such as `int add(int a) {`.
#[derive(Clone, Copy, PartialEq)]
enum Calls {
    No,
    /// With a type before the name.
    Typed,
    /// JavaScript, where they are methods, or values such as `add = (a) => {`.
    Script,
}

struct Rules {
    /// Words before the name of a function.
    functions: &'static [&'static str],
    /// Words before the name of something else, such as a class.
    others: &'static [&'static str],
    calls: Calls,
    is_loud: bool,
}

/// Words that can come before the others.
const BEFORE: &[&str] = &[
    "abstract", "actual", "annotation", "async", "case", "companion", "const", "data", "declare", "default", "export",
    "expect", "extern", "external", "fileprivate", "final", "global", "implicit", "indirect", "infix", "inline",
    "inner", "internal", "lazy", "local", "mutable", "mutating", "native", "noinline", "nonisolated", "open", "operator",
    "overload", "override", "partial", "private", "protected", "pub", "public", "readonly", "ref", "required",
    "sealed", "shared", "static", "suspend", "synchronized", "tailrec", "typedef", "unsafe", "value", "virtual",
];

/// Words that are followed by brackets but make no function.
const CONTROL: &[&str] = &[
    "assert", "await", "case", "catch", "defined", "delete", "do", "else", "elseif", "except", "fixed",
    "for", "foreach", "goto", "if", "in", "lock", "new", "not", "return", "sizeof", "super", "switch", "synchronized",
    "throw", "try", "typeof", "until", "using", "when", "while", "with", "yield",
];

fn rules(language: &Language) -> Option<Rules> {
    let rules = |functions, others| Rules { functions, others, calls: Calls::No, is_loud: false };
    let typed = |others| Rules { calls: Calls::Typed, ..rules(&[], others) };
    Some(match language.name {
        "Rust" => rules(&["fn"], &["struct", "enum", "trait", "impl", "mod", "union", "type", "macro_rules!"]),
        "Python" => rules(&["def"], &["class"]),
        "Go" => rules(&["func"], &["type"]),
        "JavaScript" | "TypeScript" | "HTML" | "Svelte" | "Vue" => Rules {
            calls: Calls::Script,
            ..rules(&["function", "function*"], &["class", "interface", "enum", "namespace", "module", "type"])
        },
        "C" | "C++" | "GLSL" | "HLSL" | "Objective-C" => {
            const OTHERS: &[&str] = &[
                "class", "struct", "enum", "union", "namespace", "concept", "@interface", "@implementation",
                "@protocol",
            ];
            typed(OTHERS)
        }
        "C#" => typed(&["class", "struct", "interface", "enum", "record", "namespace"]),
        "Java" | "Groovy" => Rules {
            functions: &["def"],
            ..typed(&["class", "interface", "enum", "record", "@interface"])
        },
        "Dart" => typed(&["class", "mixin", "enum", "extension", "typedef"]),
        "Kotlin" => rules(&["fun"], &["class", "interface", "object", "typealias"]),
        "Swift" => rules(&["func"], &["class", "struct", "enum", "protocol", "extension", "actor"]),
        "Scala" => rules(&["def"], &["class", "trait", "object", "enum"]),
        "PHP" => rules(&["function"], &["class", "interface", "trait", "enum", "namespace"]),
        "Ruby" => rules(&["def"], &["class", "module"]),
        "Lua" => rules(&["function"], &[]),
        "Perl" => rules(&["sub"], &["package"]),
        "Shell" => rules(&["function"], &[]),
        "PowerShell" => Rules { is_loud: true, ..rules(&["function", "filter"], &["class", "enum"]) },
        "Julia" => rules(&["function", "macro"], &["struct", "module", "type"]),
        "Nim" => rules(&["proc", "func", "method", "iterator", "template", "macro", "converter"], &[]),
        "Zig" => rules(&["fn"], &["test"]),
        "Pascal" => Rules {
            is_loud: true,
            ..rules(&["function", "procedure", "constructor", "destructor"], &["unit", "program"])
        },
        "Visual Basic" => Rules {
            is_loud: true,
            ..rules(
                &["sub", "function"],
                &["class", "module", "structure", "interface", "enum", "property", "namespace"],
            )
        },
        "Haskell" => rules(&[], &["data", "newtype", "class", "instance", "type", "module"]),
        "Protobuf" => rules(&["rpc"], &["message", "enum", "service"]),
        _ => return None,
    })
}

/// The functions, classes and other parts of code. `is_code` tells of a place whether it is no comment or string.
pub fn code(language: &Language, text: &str, is_code: impl Fn(usize) -> bool) -> Vec<Place> {
    let rules = rules(language);
    let has_levels = rules.is_some() && !matches!(language.name, "HTML" | "Vue" | "Svelte");
    let mut found: Vec<(usize, Option<Place>)> = Vec::new();
    let mut start = 0;
    while start < text.len() && found.len() < MOST {
        let end = text[start..].find(['\n', '\r']).map_or(text.len(), |len| start + len);
        let line = text[start..end].trim_end();
        let body = line.trim_start_matches([' ', '\t']);
        let at = start + line.len() - body.len();
        let indent = line[..line.len() - body.len()].chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
        let part = if body.is_empty() { None } else { named_part(language, body, indent) };
        let by_rules = || {
            // What a function takes can go on in the next lines. All of this one has to be in it.
            let (rest, rules) = (&text[at..near(text, at + body.len())], rules.as_ref()?);
            let by_shape = || {
                // The last thing that a constructor of C++ begins with looks like one itself.
                let goes_on = rules.calls == Calls::Typed && text[..at].trim_end().ends_with(',');
                if goes_on { None } else { by_shape(language, rules, body, rest) }
            };
            Some((indent, by_word(language, rules, body, rest).or_else(by_shape)?))
        };
        let part = part.or_else(|| if body.is_empty() { None } else { by_rules() });
        if let Some((level, name)) = part
            && let Some(name) = tidy(&name)
            && is_code(at)
        {
            found.push((level, Some(Place { name, depth: 0, at })));
        } else if has_levels && ends_others(body) && found.last().is_some_and(|(last, _)| *last >= indent) {
            found.push((indent, None));
        }
        start = end + 1;
    }
    let mut places = nested(found);
    // Further inside there is more than anyone looks for.
    match language.name {
        "JSON" => places.retain(|place| {
            let line = text[place.at..].lines().next().unwrap_or_default();
            place.depth == 0 || place.depth < 3 && line.trim_end().ends_with('{')
        }),
        "YAML" => places.retain(|place| place.depth < 2),
        _ => {}
    }
    places
}

/// Whether a line that is as far to the left as something before it shows that this is over. Some lines are further to
/// the left than what they are in.
fn ends_others(body: &str) -> bool {
    body.starts_with(is_name) && !body.ends_with(':') && !body.starts_with("where")
}

/// The end of the part of a text that starts at `at` and is not too long.
fn near(text: &str, at: usize) -> usize {
    let mut end = text.len().min(at + FAR);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// The parts of files that are no programs, with the level they are on.
fn named_part(language: &Language, body: &str, indent: usize) -> Option<(usize, String)> {
    let name = match language.name {
        "TOML" | "INI" => {
            let inner = body.strip_prefix('[')?.trim_start_matches('[');
            let name = &inner[..inner.find(']')?];
            // In a list of a TOML file, brackets have values in them.
            if indent > 0 || name.contains([',', '"']) {
                return None;
            }
            name.to_string()
        }
        "CSS" | "SCSS" | "Less" => {
            let name = body[..body.find('{')?].trim_start_matches('}').trim();
            let is_step = name.starts_with(|c: char| c.is_ascii_digit()) || matches!(name, "from" | "to");
            if is_step || name.ends_with(['#', '$', ':']) {
                return None;
            }
            name.to_string()
        }
        "Makefile" => {
            let (name, rest) = body.split_once(':')?;
            if indent > 0 || rest.starts_with(['=', ':']) || name.starts_with(['.', '#']) || name.contains(['=', '$']) {
                return None;
            }
            name.to_string()
        }
        "Batch" => {
            let name = body.strip_prefix(':')?;
            if name.starts_with(':') {
                return None;
            }
            name.split_whitespace().next()?.to_string()
        }
        "SQL" => created(body)?,
        "LaTeX" => return section(body),
        "JSON" => {
            let (name, rest) = body.strip_prefix('"')?.split_once('"')?;
            rest.trim_start().strip_prefix(':')?;
            name.to_string()
        }
        "YAML" => {
            let (name, value) = body.split_once(':')?;
            let value = value.trim();
            let is_inner = indent > 0 && !value.is_empty();
            let is_text = name.contains(' ') && !name.starts_with('"') || value.starts_with('/');
            if is_inner || is_text || body.starts_with(['-', '#']) {
                return None;
            }
            name.trim_matches('"').to_string()
        }
        "HTML" | "Vue" | "Svelte" => return html_heading(body),
        "CMake" => {
            let (word, rest) = body.split_once('(')?;
            if !matches!(word.trim_end().to_lowercase().as_str(), "function" | "macro") {
                return None;
            }
            format!("{}()", rest.split([' ', ')', '\t']).next()?)
        }
        "Dockerfile" if body.get(..5).is_some_and(|word| word.eq_ignore_ascii_case("from ")) => body.to_string(),
        "Diff" => {
            let name = body.strip_prefix("+++ ")?;
            let name = name.split('\t').next()?;
            name.strip_prefix("b/").unwrap_or(name).to_string()
        }
        "R" => {
            let end = body.find(|c: char| !(c.is_alphanumeric() || c == '.' || c == '_'))?;
            let value = body[end..].trim_start();
            let value = value.strip_prefix("<-").or_else(|| value.strip_prefix('='))?.trim_start();
            if end == 0 || !value.strip_prefix("function")?.trim_start().starts_with('(') {
                return None;
            }
            format!("{}()", &body[..end])
        }
        "Haskell" if indent == 0 => {
            let (name, _) = body.split_once(" ::")?;
            if name.contains([' ', '-']) {
                return None;
            }
            format!("{name}()")
        }
        _ => return None,
    };
    Some((indent, name))
}

/// What a statement of SQL makes.
fn created(body: &str) -> Option<String> {
    const KINDS: [&str; 9] =
        ["table", "view", "function", "procedure", "trigger", "index", "type", "schema", "database"];
    let mut words = body.split_whitespace();
    if !words.next()?.eq_ignore_ascii_case("create") {
        return None;
    }
    words.by_ref().take(5).find(|word| KINDS.iter().any(|kind| kind.eq_ignore_ascii_case(word)))?;
    const SMALL: [&str; 4] = ["if", "not", "exists", "concurrently"];
    let is_small = |word: &&str| SMALL.iter().any(|small| small.eq_ignore_ascii_case(word));
    let name = words.find(|word| !is_small(word))?;
    let name = name.split(['(', ';']).next()?;
    Some(name.replace(['`', '"', '[', ']'], ""))
}

fn section(body: &str) -> Option<(usize, String)> {
    const LEVELS: [&str; 6] = ["part", "chapter", "section", "subsection", "subsubsection", "paragraph"];
    let (command, rest) = body.strip_prefix('\\')?.split_once('{')?;
    let command = command.split('[').next()?.trim_end_matches('*');
    let level = LEVELS.iter().position(|level| *level == command)?;
    let mut open = 1;
    let end = rest.find(|c| {
        open += (c == '{') as i32 - (c == '}') as i32;
        open == 0
    });
    Some((level, rest[..end.unwrap_or(rest.len())].to_string()))
}

fn html_heading(body: &str) -> Option<(usize, String)> {
    let start = body.find("<h")?;
    let rest = &body[start + 2..];
    let level = rest.chars().next()?.to_digit(10).filter(|level| (1..=6).contains(level))?;
    let rest = &rest[1..];
    if !rest.starts_with([' ', '>']) {
        return None;
    }
    let inner = &rest[rest.find('>')? + 1..];
    let inner = &inner[..inner.find("</h").unwrap_or(inner.len())];
    let mut in_tag = false;
    let is_text = |c: &char| {
        let was_in = in_tag;
        in_tag = *c == '<' || in_tag && *c != '>';
        !in_tag && !was_in
    };
    Some((level as usize, inner.chars().filter(is_text).collect()))
}

/// The first word of a line, and what comes after it.
fn first_word(text: &str) -> (&str, &str) {
    let is_part = |(at, c): (usize, char)| c.is_alphanumeric() || c == '_' || at == 0 && c == '@';
    let end = text.char_indices().find(|part| !is_part(*part)).map_or(text.len(), |(at, _)| at);
    text.split_at(end)
}

/// A name at the start of a text, with those that it belongs to, such as `a.b` or `A::b`.
fn name_at<'a>(language: &Language, text: &'a str) -> &'a str {
    let has_dashes = matches!(language.name, "PowerShell" | "Shell");
    let mut end = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let next = chars.peek().map(|(_, c)| *c);
        let joins = matches!(c, '.' | ':' | '\\') && next.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == ':');
        if !(c.is_alphanumeric() || matches!(c, '_' | '$' | '#') || c == '-' && has_dashes || joins) {
            // Ruby and Julia have names that end so.
            let is_mark = matches!(language.name, "Ruby" | "Julia" | "Rust") && end > 0;
            if is_mark && (matches!(c, '?' | '!') || c == '=' && next == Some('(')) {
                end = at + 1;
            }
            break;
        }
        end = at + c.len_utf8();
    }
    &text[..end]
}

/// The place after the bracket that closes the one at the start.
fn after_brackets(text: &str) -> Option<usize> {
    let open = text.chars().next()?;
    let close = match open {
        '(' => ')',
        '<' => '>',
        '[' => ']',
        _ => return None,
    };
    let (mut depth, mut last) = (0, ' ');
    for (at, c) in text.char_indices() {
        if c == open {
            depth += 1;
        } else if c == close && !(close == '>' && matches!(last, '=' | '-')) {
            depth -= 1;
        }
        if depth == 0 {
            return Some(at + 1);
        }
        last = c;
    }
    None
}

/// The start of the generic types at the end, such as `<T>`.
fn before_types(text: &str) -> Option<usize> {
    let mut depth = 0;
    let is_start = |(_, c): &(usize, char)| {
        depth += (*c == '>') as i32 - (*c == '<') as i32;
        depth == 0
    };
    text.char_indices().rev().find(is_start).map(|(at, _)| at)
}

/// Leaves out generic types at the start, such as `<T>`.
fn without_types(text: &str) -> &str {
    let text = text.trim_start();
    if text.starts_with('<') { after_brackets(text).map_or("", |end| text[end..].trim_start()) } else { text }
}

/// What a word at the start of a line announces, such as `fn` or `class`.
fn by_word(language: &Language, rules: &Rules, body: &str, rest: &str) -> Option<String> {
    let mut text = body;
    loop {
        let (word, after) = first_word(text);
        if word.is_empty() {
            return None;
        }
        let small = if rules.is_loud { word.to_lowercase() } else { word.to_string() };
        if rules.functions.contains(&small.as_str()) {
            return function_name(language, after);
        }
        if rules.others.iter().any(|other| *other == small || other.strip_suffix('!') == Some(&small)) {
            let ahead = &rest[body.len() - after.len()..];
            return other_name(language, rules, word, after, ahead);
        }
        // `@deco class A`
        let is_mark = word.starts_with('@') && after.starts_with(' ');
        if !(is_mark || BEFORE.contains(&small.as_str())) {
            return None;
        }
        text = after.trim_start();
        // `pub(crate)`
        if after.starts_with('(') {
            text = after[after_brackets(after)?..].trim_start();
        }
        // `extern "C"`
        if let Some(inner) = text.strip_prefix('"') {
            text = inner[inner.find('"')? + 1..].trim_start();
        }
    }
}

fn function_name(language: &Language, after: &str) -> Option<String> {
    if !after.starts_with([' ', '\t', '*', '<']) {
        return None;
    }
    let text = without_types(after.trim_start_matches(['*', ' ', '\t'])).trim_start_matches('&');
    // A method of Go: `func (a *A) Go()`
    if language.name == "Go" && text.starts_with('(') {
        let end = after_brackets(text)?;
        let name = name_at(language, text[end..].trim_start());
        let owner = text[1..end - 1].split('[').next()?.rsplit([' ', '*']).next()?;
        let owner = if owner.is_empty() { String::new() } else { format!("{owner}.") };
        return (!name.is_empty()).then(|| format!("{owner}{name}()"));
    }
    let name = name_at(language, text);
    (!name.is_empty()).then(|| format!("{name}()"))
}

/// The name of something that is no function. `ahead` goes on after the end of the line.
fn other_name(language: &Language, rules: &Rules, word: &str, after: &str, ahead: &str) -> Option<String> {
    if word == "impl" {
        let text = without_types(after);
        let text = text.split(" where ").next()?.split('{').next()?.trim_end();
        return (!text.is_empty()).then(|| format!("impl {text}"));
    }
    let after = after.strip_prefix('!').unwrap_or(after);
    if !after.starts_with([' ', '\t']) {
        return None;
    }
    // Elsewhere, `struct a` can be the type of a function or a value.
    let is_c = matches!(language.name, "C" | "C++" | "GLSL" | "HLSL" | "Objective-C");
    if is_c && !word.starts_with('@') {
        let end = ahead.find(['{', ';', '(', ')', '='])?;
        if !ahead[end..].starts_with('{') {
            return None;
        }
        let head = ahead[..end].replace("::", "\0");
        let head = head.split(':').next()?.replace('\0', "::");
        let name = head.split_whitespace().rfind(|word| *word != "final")?;
        return Some(name.to_string());
    }
    let name = name_at(language, after.trim_start());
    let next = after.trim_start()[name.len()..].trim_start();
    if rules.calls == Calls::Script {
        let (word, _) = first_word(next);
        let goes_on = next.is_empty() || next.starts_with(['{', '<', '=']) || matches!(word, "extends" | "implements");
        if !goes_on {
            return None;
        }
    }
    (!name.is_empty()).then(|| name.to_string())
}

/// Functions without a word for them.
fn by_shape(language: &Language, rules: &Rules, body: &str, rest: &str) -> Option<String> {
    // `name = value`
    let value_of = |text: &'static str| {
        let (name, value) = body.split_once(" = ")?;
        let is_value = value.strip_prefix(text)?.starts_with([' ', '(', '{']);
        is_value.then(|| name.split_whitespace().last()).flatten()
    };
    let name = match rules.calls {
        Calls::No => match language.name {
            "Lua" => value_of("function")?,
            "Zig" => return ["struct", "enum", "union"].into_iter().find_map(value_of).map(str::to_string),
            "Shell" => {
                let name = name_at(language, body);
                let is_function = body[name.len()..].trim_start().strip_prefix('(')?.trim_start().starts_with(')');
                if name.is_empty() || !is_function {
                    return None;
                }
                name
            }
            _ => return None,
        },
        Calls::Typed => typed_function(body, rest)?,
        Calls::Script => script_method(body, rest).or_else(|| script_value(body, rest))?,
    };
    Some(format!("{name}()"))
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The start of the name at the end of a text.
fn last_name(text: &str, is_name: impl Fn(char) -> bool) -> usize {
    text.char_indices().rev().take_while(|(_, c)| is_name(*c)).last().map_or(text.len(), |(at, _)| at)
}

/// Whether a function starts after its brackets, where `text` begins. `=>` is only for some.
fn has_body(text: &str) -> bool {
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        let Some(c) = rest.chars().next() else { return false };
        match c {
            '{' => return true,
            '=' => return rest.starts_with("=>"),
            // Such as `noexcept(true)`, or what a constructor begins with: `: a(1)`.
            '(' | '[' => match after_brackets(rest) {
                Some(end) => rest = &rest[end..],
                None => return false,
            },
            c if is_name(c) || "_:&*<>,-@.?".contains(c) => rest = &rest[c.len_utf8()..],
            _ => return false,
        }
    }
}

/// `int add(int a, int b) {`
fn typed_function<'a>(body: &'a str, rest: &str) -> Option<&'a str> {
    // Of Objective-C: `- (void)add:(int)a {`
    if body.starts_with(['-', '+']) {
        let text = body[1..].trim_start();
        let text = text[after_brackets(text).filter(|_| text.starts_with('('))?..].trim_start();
        let name = text.split([':', ' ', '{', ';']).next()?;
        return (!name.is_empty() && rest.contains('{')).then_some(name);
    }
    if !(body.starts_with(|c: char| is_name(c) || matches!(c, '~' | '@')) || body.starts_with("::")) {
        return None;
    }
    let mut open = body.find('(')?;
    let mut before = body[..open].trim_end();
    let operator = before.find("operator").filter(|at| !before[at + 8..].starts_with(is_name));
    if operator.is_some() && before.ends_with("operator") {
        // `operator()(int a)`
        open += body[open..].find(")(")? + 1;
        before = &body[..open];
    }
    let name = match operator {
        Some(at) => &before[last_name(&before[..at], |c| is_name(c) || c == ':')..],
        None => {
            // `Go<T>(a)`
            let end = if before.ends_with('>') { before_types(before)? } else { before.len() };
            let start = last_name(&before[..end], |c| is_name(c) || matches!(c, ':' | '~'));
            &before[start..end]
        }
    };
    let words = before[..name.as_ptr() as usize - body.as_ptr() as usize].trim();
    let first = first_word(body).0;
    let is_control = CONTROL.contains(&name) || CONTROL.contains(&first);
    let is_other =
        words.contains(['=', '(', '"', '\'', ';', '{', '}', '+', '/']) || words.ends_with(['.', '@', '-', ',']);
    if is_control || is_other || name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let after = &rest[open + after_brackets(&rest[open..])?..];
    if words.is_empty() && !name.contains(':') {
        // A constructor, or a macro.
        let is_loud = name.len() > 1 && !name.contains(char::is_lowercase);
        if is_loud || !after.trim_start().starts_with(['{', ':']) {
            return None;
        }
    }
    has_body(after).then_some(name)
}

/// `add(a, b) {` in a class or an object.
fn script_method<'a>(body: &'a str, rest: &str) -> Option<&'a str> {
    let mut text = body;
    loop {
        let (word, after) = first_word(text);
        let is_before = BEFORE.contains(&word) || matches!(word, "get" | "set");
        if !(is_before && after.starts_with(' ')) {
            break;
        }
        text = after.trim_start();
    }
    let text = text.trim_start_matches('*');
    let end = text.find(|c| !(is_name(c) || matches!(c, '$' | '#'))).unwrap_or(text.len());
    let (name, after) = text.split_at(end);
    let after = without_types(after);
    if name.is_empty() || !after.starts_with('(') || CONTROL.contains(&name) || name == "function" {
        return None;
    }
    let after = &rest[body.len() - after.len()..];
    let after = after[after_brackets(after)?..].split(['\r', '\n']).next()?.trim();
    (after.starts_with(['{', ':']) && after.contains('{') && !after.starts_with("{}(")).then_some(name)
}

/// `add = (a, b) => {`, or `add: function (a, b) {` in an object.
fn script_value<'a>(body: &'a str, rest: &str) -> Option<&'a str> {
    let mut text = body;
    loop {
        let (word, after) = first_word(text);
        if !((BEFORE.contains(&word) || matches!(word, "let" | "var")) && after.starts_with(' ')) {
            break;
        }
        text = after.trim_start();
    }
    let end = text.find(|c| !(is_name(c) || matches!(c, '$' | '#' | '.'))).unwrap_or(text.len());
    let (name, after) = text.split_at(end);
    let ahead = |after: &str| &rest[body.len() - after.len()..];
    let after = after.trim_start();
    if name.is_empty() || name.starts_with(['.', '#']) && name.len() == 1 {
        return None;
    }
    if let Some(value) = after.strip_prefix(':') {
        if let Some(open) = value.trim_end().strip_suffix('{')
            && is_script_function(ahead(value))
            && (open.trim_end().ends_with("=>") || open.contains("function"))
        {
            return Some(name);
        }
        if value.trim_start().starts_with("function") && is_script_function(ahead(value)) {
            return Some(name);
        }
        // `add: Type = (a) => {`
        let is_sign = |at: &usize| !value[at + 1..].starts_with(['=', '>']);
        let at = value.match_indices(" =").map(|(at, _)| at + 1).find(is_sign)?;
        return is_script_function(ahead(&value[at + 1..])).then_some(name);
    }
    let value = after.strip_prefix('=').filter(|value| !value.starts_with(['=', '>']))?;
    is_script_function(ahead(value)).then_some(name)
}

fn is_script_function(text: &str) -> bool {
    let mut text = text.trim_start();
    // What React puts around some.
    for around in ["React.memo", "React.forwardRef", "React.useCallback", "memo", "forwardRef", "useCallback"] {
        if let Some(inner) = text.strip_prefix(around)
            && let Some(inner) = without_types(inner).strip_prefix('(')
        {
            text = inner.trim_start();
            break;
        }
    }
    let after_async = text.strip_prefix("async").filter(|rest| rest.starts_with([' ', '(', '<']));
    let text = without_types(after_async.unwrap_or(text));
    let (word, after) = first_word(text);
    if word == "function" {
        return true;
    }
    if !word.is_empty() {
        return after.trim_start().starts_with("=>");
    }
    let Some(end) = after_brackets(text).filter(|_| text.starts_with('(')) else { return false };
    let after = text[end..].trim_start();
    let line = after.split(['\r', '\n']).next().unwrap_or_default();
    after.starts_with("=>") || line.starts_with(':') && line.contains("=>")
}
