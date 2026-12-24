use mdcore::text::*;

#[test]
fn every_encoding_round_trips_byte_for_byte() {
    let cases: [(&[u8], &str, Encoding); 5] = [
        (b"h\xC3\xA9", "hé", Encoding::Utf8),
        (b"\xEF\xBB\xBFh\xC3\xA9", "hé", Encoding::Utf8Bom),
        (b"\xFF\xFEh\0\xE9\0", "hé", Encoding::Utf16Le),
        (b"\xFE\xFF\0h\0\xE9", "hé", Encoding::Utf16Be),
        (b"caf\xE9 \x80 \x93x\x94", "café € “x”", Encoding::Windows1252),
    ];
    for (bytes, text, encoding) in cases {
        assert_eq!(decode(bytes), (text.to_string(), encoding));
        assert_eq!(encode(text, encoding), (bytes.to_vec(), encoding));
    }
}

#[test]
fn every_byte_value_survives_the_ansi_fallback() {
    let bytes: Vec<u8> = (1..=255).collect();
    let (text, encoding) = decode(&bytes);
    assert_eq!(encoding, Encoding::Windows1252);
    assert_eq!(encode(&text, encoding).0, bytes);
}

#[test]
fn ansi_files_become_utf8_when_text_no_longer_fits() {
    assert_eq!(encode("é😀", Encoding::Windows1252), ("é😀".as_bytes().to_vec(), Encoding::Utf8));
}

#[test]
fn damaged_utf16_falls_back_to_a_lossless_encoding() {
    // Odd length and a lone surrogate: neither can be decoded as UTF-16 and saved back.
    for bytes in [&b"\xFF\xFEh\0x"[..], &b"\xFF\xFE\x00\xD8"[..]] {
        let (text, encoding) = decode(bytes);
        assert_eq!(encode(&text, encoding).0, bytes);
    }
}

#[test]
fn dominant_line_ending_wins() {
    assert_eq!(detect_eol("a\r\nb\r\nc\n"), Some(Eol::CrLf));
    assert_eq!(detect_eol("a\nb\r\nc\n"), Some(Eol::Lf));
    assert_eq!(detect_eol("a\rb"), Some(Eol::Cr));
    assert_eq!(detect_eol("a"), None);
}
