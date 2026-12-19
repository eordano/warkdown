//! Zero-dependency charset sniffing and decoding (UTF-8, UTF-16, Windows-1252 / ISO-8859-1)
//! with zero-copy `Cow::Borrowed` fast path for valid UTF-8.

use std::borrow::Cow;

/// Windows-1252 mapping for bytes 0x80..=0x9F (WHATWG treats ISO-8859-1 as Windows-1252).
pub const WIN1252_C1: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}', '\u{017D}', '\u{008F}',
    '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

/// Extract charset parameter from a Content-Type header value.
pub fn charset_from_content_type(content_type: &str) -> Option<String> {
    let lower = content_type.to_ascii_lowercase();
    let mut pos = 0;
    while let Some(idx) = lower[pos..].find("charset") {
        let start = pos + idx + 7;
        let rest = &content_type[start..];
        let trimmed = rest.trim_start();
        if let Some(after_eq) = trimmed.strip_prefix('=') {
            let after_eq = after_eq.trim_start();
            let val = if let Some(q) = after_eq.strip_prefix('"') {
                q.split('"').next().unwrap_or("")
            } else if let Some(q) = after_eq.strip_prefix('\'') {
                q.split('\'').next().unwrap_or("")
            } else {
                after_eq
                    .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '.' | '_' | '-'))
                    .next()
                    .unwrap_or("")
            };
            let val = val.trim();
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
        pos = start;
    }
    None
}

/// Sniff `<meta charset="...">` or `<meta http-equiv="content-type" content="...charset=...">`
/// from the first 4096 bytes of an HTML document.
pub fn charset_from_html_head(bytes: &[u8]) -> Option<String> {
    let limit = bytes.len().min(4096);
    let head = String::from_utf8_lossy(&bytes[..limit]);
    let lower = head.to_ascii_lowercase();

    let mut i = 0;
    while let Some(rel) = lower[i..].find("<meta") {
        let tag_start = i + rel;
        let after = tag_start + 5;
        if after < lower.len() {
            let next_b = lower.as_bytes()[after];
            if !next_b.is_ascii_whitespace() && next_b != b'/' {
                i = after;
                continue;
            }
        }
        let Some(end_rel) = lower[after..].find('>') else {
            break;
        };
        let tag = &head[after..after + end_rel];
        if let Some(cs) = charset_from_content_type(tag) {
            return Some(cs);
        }
        i = after + end_rel + 1;
    }

    if let Some(xml_start) = lower.find("<?xml")
        && let Some(xml_end) = lower[xml_start..].find("?>") {
            let decl = &head[xml_start..xml_start + xml_end];
            let decl_l = decl.to_ascii_lowercase();
            if let Some(enc_idx) = decl_l.find("encoding") {
                let rest = decl[enc_idx + 8..].trim_start();
                if let Some(after_eq) = rest.strip_prefix('=') {
                    let after_eq = after_eq.trim_start();
                    let val = if let Some(q) = after_eq.strip_prefix('"') {
                        q.split('"').next().unwrap_or("")
                    } else if let Some(q) = after_eq.strip_prefix('\'') {
                        q.split('\'').next().unwrap_or("")
                    } else {
                        ""
                    };
                    if !val.is_empty() {
                        return Some(val.to_string());
                    }
                }
            }
        }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encoding {
    Utf8,
    Utf16Le,
    Utf16Be,
    Windows1252,
    Iso8859_15,
}

fn normalize_label(label: &str) -> Option<Encoding> {
    let mut norm = String::with_capacity(label.len());
    for b in label.bytes() {
        if b.is_ascii_alphanumeric() {
            norm.push((b as char).to_ascii_lowercase());
        }
    }
    match norm.as_str() {
        "utf8" | "unicode11utf8" | "unicode20utf8" | "xunicode20utf8" => Some(Encoding::Utf8),
        "utf16" | "utf16le" | "ucs2" | "unicode" | "iso10646ucs2" => Some(Encoding::Utf16Le),
        "utf16be" | "unicodefffe" => Some(Encoding::Utf16Be),
        "iso88591" | "latin1" | "l1" | "windows1252" | "cp1252" | "xcp1252" | "ascii"
        | "usascii" | "ansix341968" | "cp819" | "ibm819" | "csisolatin1" => {
            Some(Encoding::Windows1252)
        }
        "iso885915" | "latin9" | "l9" | "csisolatin9" => Some(Encoding::Iso8859_15),
        _ => None,
    }
}

fn decode_windows1252(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if b == 0 {
            continue;
        } else if !(0x80..0xA0).contains(&b) {
            out.push(b as char);
        } else {
            out.push(WIN1252_C1[(b - 0x80) as usize]);
        }
    }
    out
}

fn decode_iso8859_15(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if b == 0 {
            continue;
        }
        let ch = match b {
            0xA4 => '\u{20AC}',
            0xA6 => '\u{0160}',
            0xA8 => '\u{0161}',
            0xB4 => '\u{017D}',
            0xB8 => '\u{017E}',
            0xBC => '\u{0152}',
            0xBD => '\u{0153}',
            0xBE => '\u{0178}',
            _ => b as char,
        };
        out.push(ch);
    }
    out
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let (chunks, _) = bytes.as_chunks::<2>();
    let units: Vec<u16> = chunks
        .iter()
        .map(|&p| if little_endian { u16::from_le_bytes(p) } else { u16::from_be_bytes(p) })
        .filter(|&u| u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

fn strip_nul_utf8(s: &str) -> String {
    if s.as_bytes().contains(&0) {
        s.replace('\0', "")
    } else {
        s.to_string()
    }
}

/// Zero-copy fast path when input is valid UTF-8 without NUL bytes.
pub fn decode_cow<'a>(bytes: &'a [u8], content_type: &str, is_html: bool) -> Cow<'a, str> {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        if let Ok(s) = std::str::from_utf8(rest)
            && !s.as_bytes().contains(&0) {
                return Cow::Borrowed(s);
            }
        return Cow::Owned(strip_nul_utf8(&String::from_utf8_lossy(rest)));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return Cow::Owned(decode_utf16(rest, true));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return Cow::Owned(decode_utf16(rest, false));
    }

    let hint = charset_from_content_type(content_type)
        .and_then(|s| normalize_label(&s))
        .or_else(|| {
            if is_html {
                charset_from_html_head(bytes).and_then(|s| normalize_label(&s))
            } else {
                None
            }
        });

    if let Some(enc) = hint {
        return match enc {
            Encoding::Utf8 => {
                if let Ok(s) = std::str::from_utf8(bytes)
                    && !s.as_bytes().contains(&0) {
                        return Cow::Borrowed(s);
                    }
                Cow::Owned(strip_nul_utf8(&String::from_utf8_lossy(bytes)))
            }
            Encoding::Utf16Le => Cow::Owned(decode_utf16(bytes, true)),
            Encoding::Utf16Be => Cow::Owned(decode_utf16(bytes, false)),
            Encoding::Windows1252 => Cow::Owned(decode_windows1252(bytes)),
            Encoding::Iso8859_15 => Cow::Owned(decode_iso8859_15(bytes)),
        };
    }

    if let Ok(s) = std::str::from_utf8(bytes) {
        if !s.as_bytes().contains(&0) {
            return Cow::Borrowed(s);
        }
        return Cow::Owned(s.replace('\0', ""));
    }

    let (mut valid_mb, mut invalid_bytes) = (0usize, 0usize);
    let mut slice = bytes;
    while !slice.is_empty() {
        match std::str::from_utf8(slice) {
            Ok(valid) => {
                valid_mb += valid.bytes().filter(|&b| b >= 0x80).count();
                break;
            }
            Err(e) => {
                let good = &slice[..e.valid_up_to()];
                valid_mb += good.iter().filter(|&&b| b >= 0x80).count();
                let bad_len = e.error_len().unwrap_or(slice.len() - e.valid_up_to());
                invalid_bytes += bad_len;
                slice = &slice[e.valid_up_to() + bad_len..];
            }
        }
    }

    if valid_mb > invalid_bytes * 4 {
        Cow::Owned(strip_nul_utf8(&String::from_utf8_lossy(bytes)))
    } else {
        Cow::Owned(decode_windows1252(bytes))
    }
}

/// Decode raw HTTP response bytes using BOM, Content-Type charset, HTML `<meta charset>`,
/// or heuristic UTF-8 / Windows-1252 fallback. Always strips NUL bytes.
pub fn decode(bytes: &[u8], content_type: &str, is_html: bool) -> String {
    decode_cow(bytes, content_type, is_html).into_owned()
}
