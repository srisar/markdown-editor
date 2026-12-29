//! Reading and writing text files without damaging them.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// What Windows calls ANSI. Used when a file is not valid Unicode.
    Windows1252,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eol {
    CrLf,
    Lf,
    Cr,
}

/// Windows-1252 characters for bytes 0x80..=0x9F. Bytes it leaves undefined map to
/// the control character with the same number, so every file can be saved back unchanged.
const CP1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// Whether a file that starts like this is text, rather than a picture or a program.
pub fn is_text(start: &[u8]) -> bool {
    // Every other byte can be zero in UTF-16.
    start.starts_with(b"\xFF\xFE") || start.starts_with(b"\xFE\xFF") || !start.contains(&0)
}

pub fn decode(bytes: &[u8]) -> (String, Encoding) {
    let unicode = if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        std::str::from_utf8(rest).ok().map(|text| (text.to_string(), Encoding::Utf8Bom))
    } else if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        utf16(rest, u16::from_le_bytes).map(|text| (text, Encoding::Utf16Le))
    } else if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        utf16(rest, u16::from_be_bytes).map(|text| (text, Encoding::Utf16Be))
    } else {
        std::str::from_utf8(bytes).ok().map(|text| (text.to_string(), Encoding::Utf8))
    };
    unicode.unwrap_or_else(|| {
        let text = bytes.iter().map(|&byte| match byte {
            0x80..=0x9F => CP1252[byte as usize - 0x80],
            _ => byte as char,
        });
        (text.collect(), Encoding::Windows1252)
    })
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Option<String> {
    let (pairs, []) = bytes.as_chunks::<2>() else { return None };
    char::decode_utf16(pairs.iter().map(|&pair| unit(pair))).collect::<Result<_, _>>().ok()
}

/// Encodes text for saving. Falls back to UTF-8 if `encoding` can't hold it,
/// and returns the encoding actually used.
pub fn encode(text: &str, encoding: Encoding) -> (Vec<u8>, Encoding) {
    let bytes = match encoding {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => [b"\xEF\xBB\xBF", text.as_bytes()].concat(),
        Encoding::Utf16Le => utf16_bytes(text, u16::to_le_bytes),
        Encoding::Utf16Be => utf16_bytes(text, u16::to_be_bytes),
        Encoding::Windows1252 => match text.chars().map(cp1252).collect() {
            Some(bytes) => bytes,
            None => return (text.as_bytes().to_vec(), Encoding::Utf8),
        },
    };
    (bytes, encoding)
}

fn utf16_bytes(text: &str, bytes: fn(u16) -> [u8; 2]) -> Vec<u8> {
    std::iter::once(0xFEFF).chain(text.encode_utf16()).flat_map(bytes).collect()
}

fn cp1252(c: char) -> Option<u8> {
    match c as u32 {
        code @ (0..=0x7F | 0xA0..=0xFF) => Some(code as u8),
        _ => CP1252.iter().position(|&other| other == c).map(|index| index as u8 + 0x80),
    }
}

/// The most common line ending, or `None` if there is no line break.
pub fn detect_eol(text: &str) -> Option<Eol> {
    let crlf = text.matches("\r\n").count();
    let lf = text.matches('\n').count() - crlf;
    let cr = text.matches('\r').count() - crlf;
    let (count, eol) = [(crlf, Eol::CrLf), (lf, Eol::Lf), (cr, Eol::Cr)]
        .into_iter()
        .max_by_key(|&(count, _)| count)?;
    (count > 0).then_some(eol)
}
