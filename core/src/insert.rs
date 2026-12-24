//! Writes links and pictures as markdown, and finds the link at the caret.
use std::ops::Range;
use std::path::{Component, Path};

/// How far a link may stretch, so that odd text can't make the search slow.
const REACH: usize = 4000;

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub range: Range<usize>,
    pub label: String,
    pub address: String,
    /// What follows the address, such as `"a title"`.
    pub rest: String,
}

/// 1 to 6 for a heading, 0 for anything else.
pub fn heading_level(line: &str) -> usize {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if hashes <= 6 && line[hashes..].starts_with(' ') { hashes } else { 0 }
}

/// Writes `[label](address)`. The label may hold markdown such as `**bold**`.
pub fn write_link(label: &str, address: &str, rest: &str) -> String {
    let address = one_line(address).replace('\\', "/");
    let label = if label.trim().is_empty() { address.clone() } else { one_line(label) };
    let address = if address.starts_with("www.") { format!("https://{address}") } else { address };
    let address = if address.contains([' ', '(', ')', '<', '>']) {
        format!("<{}>", address.replace('<', "%3C").replace('>', "%3E"))
    } else {
        address
    };
    let space = if rest.is_empty() { "" } else { " " };
    format!("[{}]({address}{space}{rest})", escape(&label))
}

/// Writes a picture with the file's name as its description.
pub fn write_image(name: &str, address: &str) -> String {
    let name = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    format!("![{}]({address})", escape(name))
}

fn one_line(text: &str) -> String {
    text.split(['\r', '\n']).map(str::trim).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Escapes what would end a label early. Other escapes, such as `\*`, are left as written.
fn escape(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        let special = match c {
            '[' | ']' => true,
            '\\' => matches!(chars.peek(), None | Some('[' | ']' | '\\')),
            _ => false,
        };
        if special {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Undoes `escape`, to show a label for editing.
pub fn unescape(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek() {
            Some(&next @ ('[' | ']' | '\\')) if c == '\\' => {
                out.push(next);
                chars.next();
            }
            _ => out.push(c),
        }
    }
    out
}

/// The link that holds the whole selection or the caret, if there is one.
pub fn link_at(line: &str, selection: Range<usize>) -> Option<Link> {
    let bytes = line.as_bytes();
    let mut at = selection.start.saturating_sub(REACH);
    while at <= selection.start && at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 1,
            b'[' if at == 0 || bytes[at - 1] != b'!' => {
                if let Some(link) = read_link(line, at)
                    && link.range.end >= selection.end
                    && link.range.end >= selection.start
                {
                    return Some(link);
                }
            }
            _ => {}
        }
        at += 1;
    }
    None
}

fn read_link(line: &str, start: usize) -> Option<Link> {
    let bytes = line.as_bytes();
    let middle = closing(bytes, start, b'[', b']')?;
    if bytes.get(middle + 1) != Some(&b'(') {
        return None;
    }
    let inside = middle + 2;
    let (address, end_of_address) = if bytes.get(inside) == Some(&b'<') {
        let end = inside + 1 + line[inside + 1..].find('>')?;
        (&line[inside + 1..end], end + 1)
    } else {
        let limit = closing(bytes, middle + 1, b'(', b')')?;
        let end = line[inside..limit].find(' ').map_or(limit, |space| inside + space);
        (&line[inside..end], end)
    };
    // A title may hold brackets, so look for its closing quote first.
    let rest_at = end_of_address + bytes[end_of_address..].iter().take_while(|&&b| b == b' ').count();
    let quote = bytes.get(rest_at).filter(|&&b| b == b'"' || b == b'\'');
    let end = match quote {
        Some(&quote) => {
            let close = rest_at + 1 + bytes[rest_at + 1..].iter().position(|&b| b == quote)?;
            close + 1 + bytes[close + 1..].iter().position(|&b| b == b')')?
        }
        None => rest_at + bytes[rest_at..].iter().position(|&b| b == b')')?,
    };
    Some(Link {
        range: start..end + 1,
        label: unescape(&line[start + 1..middle]),
        address: address.to_string(),
        rest: line[rest_at..end].trim().to_string(),
    })
}

/// Where the bracket opened at `open` closes.
fn closing(bytes: &[u8], open: usize, up: u8, down: u8) -> Option<usize> {
    let (mut depth, mut at) = (0, open);
    while at < bytes.len().min(open + REACH) {
        match bytes[at] {
            b'\\' => at += 1,
            b if b == up => depth += 1,
            b if b == down => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
        at += 1;
    }
    None
}

/// The address of `file` as seen from `folder`, or `None` if it lies elsewhere.
pub fn address_within(folder: &Path, file: &Path) -> Option<String> {
    let text = |part: Component| part.as_os_str().to_string_lossy().into_owned();
    let mut parts = file.components();
    for expected in folder.components() {
        // Windows ignores case in paths.
        if text(parts.next()?).to_lowercase() != text(expected).to_lowercase() {
            return None;
        }
    }
    let mut out = String::new();
    for part in parts {
        let Component::Normal(_) = part else { return None };
        if !out.is_empty() {
            out.push('/');
        }
        for c in text(part).chars() {
            // These would end the address or change its meaning.
            if c.is_ascii() && !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_' | '.' | '~' | ',' | '+' | '=' | '@') {
                out += &format!("%{:02X}", c as u32);
            } else {
                out.push(c);
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

/// `name` itself, or `name-2`, `name-3` and so on if it is taken.
pub fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let (stem, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    let numbered = (2..).map(|number| format!("{stem}-{number}{extension}"));
    std::iter::once(name.to_string()).chain(numbered).find(|name| !taken(name)).unwrap_or_default()
}

/// Whether the preview can show this kind of file.
pub fn is_picture(path: &Path) -> bool {
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "ico")
}
