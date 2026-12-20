//! Zero-dependency HTML5-compatible tokenizer, entity decoder, and arena tree builder.

use crate::dom::{
    ascii_contains_ignore_case, Atom, AttrEntry, Document, NodeId, NodeKind, TextSpan, NO_ATTR,
};
use crate::encoding::WIN1252_C1;

/// Sorted table of common HTML5 named entities (binary-searched with zero startup cost).
const NAMED_ENTITIES: &[(&str, &str)] = &[
    ("AElig", "\u{00C6}"),
    ("Aacute", "\u{00C1}"),
    ("Acirc", "\u{00C2}"),
    ("Agrave", "\u{00C0}"),
    ("Alpha", "\u{0391}"),
    ("Aring", "\u{00C5}"),
    ("Atilde", "\u{00C3}"),
    ("Auml", "\u{00C4}"),
    ("Beta", "\u{0392}"),
    ("Ccedil", "\u{00C7}"),
    ("Chi", "\u{03A7}"),
    ("Dagger", "\u{2021}"),
    ("Delta", "\u{0394}"),
    ("ETH", "\u{00D0}"),
    ("Eacute", "\u{00C9}"),
    ("Ecirc", "\u{00CA}"),
    ("Egrave", "\u{00C8}"),
    ("Epsilon", "\u{0395}"),
    ("Eta", "\u{0397}"),
    ("Euml", "\u{00CB}"),
    ("Gamma", "\u{0393}"),
    ("Iacute", "\u{00CD}"),
    ("Icirc", "\u{00CE}"),
    ("Igrave", "\u{00CC}"),
    ("Iota", "\u{0399}"),
    ("Iuml", "\u{00CF}"),
    ("Kappa", "\u{039A}"),
    ("Lambda", "\u{039B}"),
    ("Mu", "\u{039C}"),
    ("Ntilde", "\u{00D1}"),
    ("Nu", "\u{039D}"),
    ("OElig", "\u{0152}"),
    ("Oacute", "\u{00D3}"),
    ("Ocirc", "\u{00D4}"),
    ("Ograve", "\u{00D2}"),
    ("Omega", "\u{03A9}"),
    ("Omicron", "\u{039F}"),
    ("Oslash", "\u{00D8}"),
    ("Otilde", "\u{00D5}"),
    ("Ouml", "\u{00D6}"),
    ("Phi", "\u{03A6}"),
    ("Pi", "\u{03A0}"),
    ("Prime", "\u{2033}"),
    ("Psi", "\u{03A8}"),
    ("Rho", "\u{03A1}"),
    ("Scaron", "\u{0160}"),
    ("Sigma", "\u{03A3}"),
    ("THORN", "\u{00DE}"),
    ("Tau", "\u{03A4}"),
    ("Theta", "\u{0398}"),
    ("Uacute", "\u{00DA}"),
    ("Ucirc", "\u{00DB}"),
    ("Ugrave", "\u{00D9}"),
    ("Upsilon", "\u{03A5}"),
    ("Uuml", "\u{00DC}"),
    ("Xi", "\u{039E}"),
    ("Yacute", "\u{00DD}"),
    ("Yuml", "\u{0178}"),
    ("Zeta", "\u{0396}"),
    ("aacute", "\u{00E1}"),
    ("acirc", "\u{00E2}"),
    ("acute", "\u{00B4}"),
    ("aelig", "\u{00E6}"),
    ("agrave", "\u{00E0}"),
    ("alpha", "\u{03B1}"),
    ("amp", "&"),
    ("and", "\u{2227}"),
    ("ang", "\u{2220}"),
    ("apos", "'"),
    ("aring", "\u{00E5}"),
    ("ast", "*"),
    ("asymp", "\u{2248}"),
    ("atilde", "\u{00E3}"),
    ("auml", "\u{00E4}"),
    ("bdquo", "\u{201E}"),
    ("beta", "\u{03B2}"),
    ("brvbar", "\u{00A6}"),
    ("bsol", "\\"),
    ("bull", "\u{2022}"),
    ("cap", "\u{2229}"),
    ("ccedil", "\u{00E7}"),
    ("cedil", "\u{00B8}"),
    ("cent", "\u{00A2}"),
    ("chi", "\u{03C7}"),
    ("circ", "\u{02C6}"),
    ("clubs", "\u{2663}"),
    ("colon", ":"),
    ("comma", ","),
    ("commat", "@"),
    ("cong", "\u{2245}"),
    ("copy", "\u{00A9}"),
    ("crarr", "\u{21B5}"),
    ("cup", "\u{222A}"),
    ("curren", "\u{00A4}"),
    ("dArr", "\u{21D3}"),
    ("dagger", "\u{2020}"),
    ("darr", "\u{2193}"),
    ("deg", "\u{00B0}"),
    ("delta", "\u{03B4}"),
    ("diams", "\u{2666}"),
    ("divide", "\u{00F7}"),
    ("dollar", "$"),
    ("eacute", "\u{00E9}"),
    ("ecirc", "\u{00EA}"),
    ("egrave", "\u{00E8}"),
    ("empty", "\u{2205}"),
    ("emsp", "\u{2003}"),
    ("ensp", "\u{2002}"),
    ("epsilon", "\u{03B5}"),
    ("equals", "="),
    ("equiv", "\u{2261}"),
    ("eta", "\u{03B7}"),
    ("eth", "\u{00F0}"),
    ("euml", "\u{00EB}"),
    ("euro", "\u{20AC}"),
    ("excl", "!"),
    ("exist", "\u{2203}"),
    ("fnof", "\u{0192}"),
    ("forall", "\u{2200}"),
    ("frac12", "\u{00BD}"),
    ("frac14", "\u{00BC}"),
    ("frac34", "\u{00BE}"),
    ("gamma", "\u{03B3}"),
    ("ge", "\u{2265}"),
    ("grave", "`"),
    ("gt", ">"),
    ("hArr", "\u{21D4}"),
    ("harr", "\u{2194}"),
    ("hat", "^"),
    ("hearts", "\u{2665}"),
    ("hellip", "\u{2026}"),
    ("iacute", "\u{00ED}"),
    ("icirc", "\u{00EE}"),
    ("iexcl", "\u{00A1}"),
    ("igrave", "\u{00EC}"),
    ("infin", "\u{221E}"),
    ("int", "\u{222B}"),
    ("iota", "\u{03B9}"),
    ("iquest", "\u{00BF}"),
    ("isin", "\u{2208}"),
    ("iuml", "\u{00EF}"),
    ("kappa", "\u{03BA}"),
    ("lArr", "\u{21D0}"),
    ("lambda", "\u{03BB}"),
    ("laquo", "\u{00AB}"),
    ("larr", "\u{2190}"),
    ("lceil", "\u{2308}"),
    ("lcub", "{"),
    ("ldquo", "\u{201C}"),
    ("le", "\u{2264}"),
    ("lfloor", "\u{230A}"),
    ("lowast", "\u{2217}"),
    ("lowbar", "_"),
    ("loz", "\u{25CA}"),
    ("lpar", "("),
    ("lrm", "\u{200E}"),
    ("lsaquo", "\u{2039}"),
    ("lsqb", "["),
    ("lsquo", "\u{2018}"),
    ("lt", "<"),
    ("macr", "\u{00AF}"),
    ("mdash", "\u{2014}"),
    ("micro", "\u{00B5}"),
    ("middot", "\u{00B7}"),
    ("minus", "\u{2212}"),
    ("mldr", "\u{2026}"),
    ("mu", "\u{03BC}"),
    ("nabla", "\u{2207}"),
    ("nbsp", "\u{00A0}"),
    ("ndash", "\u{2013}"),
    ("ne", "\u{2260}"),
    ("ni", "\u{220B}"),
    ("nldr", "\u{2025}"),
    ("not", "\u{00AC}"),
    ("notin", "\u{2209}"),
    ("nsub", "\u{2284}"),
    ("ntilde", "\u{00F1}"),
    ("nu", "\u{03BD}"),
    ("num", "#"),
    ("oacute", "\u{00F3}"),
    ("ocirc", "\u{00F4}"),
    ("oelig", "\u{0153}"),
    ("ograve", "\u{00F2}"),
    ("oline", "\u{203E}"),
    ("omega", "\u{03C9}"),
    ("omicron", "\u{03BF}"),
    ("oplus", "\u{2295}"),
    ("or", "\u{2228}"),
    ("ordf", "\u{00AA}"),
    ("ordm", "\u{00BA}"),
    ("oslash", "\u{00F8}"),
    ("otilde", "\u{00F5}"),
    ("otimes", "\u{2297}"),
    ("ouml", "\u{00F6}"),
    ("para", "\u{00B6}"),
    ("part", "\u{2202}"),
    ("percnt", "%"),
    ("period", "."),
    ("permil", "\u{2030}"),
    ("perp", "\u{22A5}"),
    ("phi", "\u{03C6}"),
    ("pi", "\u{03C0}"),
    ("plus", "+"),
    ("plusmn", "\u{00B1}"),
    ("pound", "\u{00A3}"),
    ("prime", "\u{2032}"),
    ("prod", "\u{220F}"),
    ("prop", "\u{221D}"),
    ("psi", "\u{03C8}"),
    ("quest", "?"),
    ("quot", "\""),
    ("rArr", "\u{21D2}"),
    ("radic", "\u{221A}"),
    ("raquo", "\u{00BB}"),
    ("rarr", "\u{2192}"),
    ("rceil", "\u{2309}"),
    ("rcub", "}"),
    ("rdquo", "\u{201D}"),
    ("reg", "\u{00AE}"),
    ("rfloor", "\u{230B}"),
    ("rho", "\u{03C1}"),
    ("rlm", "\u{200F}"),
    ("rpar", ")"),
    ("rsaquo", "\u{203A}"),
    ("rsqb", "]"),
    ("rsquo", "\u{2019}"),
    ("sbquo", "\u{201A}"),
    ("scaron", "\u{0161}"),
    ("sdot", "\u{22C5}"),
    ("sect", "\u{00A7}"),
    ("semi", ";"),
    ("shy", "\u{00AD}"),
    ("sigma", "\u{03C3}"),
    ("sigmaf", "\u{03C2}"),
    ("sim", "\u{223C}"),
    ("sol", "/"),
    ("spades", "\u{2660}"),
    ("sub", "\u{2282}"),
    ("sube", "\u{2286}"),
    ("sum", "\u{2211}"),
    ("sup", "\u{2283}"),
    ("sup1", "\u{00B9}"),
    ("sup2", "\u{00B2}"),
    ("sup3", "\u{00B3}"),
    ("supe", "\u{2287}"),
    ("szlig", "\u{00DF}"),
    ("tau", "\u{03C4}"),
    ("there4", "\u{2234}"),
    ("theta", "\u{03B8}"),
    ("thinsp", "\u{2009}"),
    ("thorn", "\u{00FE}"),
    ("tilde", "\u{02DC}"),
    ("times", "\u{00D7}"),
    ("trade", "\u{2122}"),
    ("uArr", "\u{21D1}"),
    ("uacute", "\u{00FA}"),
    ("uarr", "\u{2191}"),
    ("ucirc", "\u{00FB}"),
    ("ugrave", "\u{00F9}"),
    ("uml", "\u{00A8}"),
    ("upsilon", "\u{03C5}"),
    ("uuml", "\u{00FC}"),
    ("verbar", "|"),
    ("vert", "|"),
    ("xi", "\u{03BE}"),
    ("yacute", "\u{00FD}"),
    ("yen", "\u{00A5}"),
    ("yuml", "\u{00FF}"),
    ("zeta", "\u{03B6}"),
    ("zwj", "\u{200D}"),
    ("zwnj", "\u{200C}"),
];

/// Default safety caps to prevent memory/stack exhaustion on hostile HTML (especially in WASM).
pub const MAX_OPEN_DEPTH: usize = 2_560;
pub const MAX_NODES: usize = 2_500_000;
pub const MAX_ATTRS_PER_ELEMENT: usize = 1_280;

/// Runtime-configurable safety limits for HTML parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseLimits {
    pub max_open_depth: usize,
    pub max_nodes: usize,
    pub max_attrs_per_element: usize,
}

impl Default for ParseLimits {
    fn default() -> Self {
        Self {
            max_open_depth: MAX_OPEN_DEPTH,
            max_nodes: MAX_NODES,
            max_attrs_per_element: MAX_ATTRS_PER_ELEMENT,
        }
    }
}

impl ParseLimits {
    #[inline]
    pub fn normalized(self) -> Self {
        Self {
            max_open_depth: self.max_open_depth.max(1),
            max_nodes: self.max_nodes.max(1),
            max_attrs_per_element: self.max_attrs_per_element.max(1),
        }
    }
}

enum EntityOut {
    Str(&'static str),
    Char(char),
}

/// Decode HTML entities (`&amp;`, `&#123;`, `&#x1F600;`) directly into `out`.
pub fn decode_entities_into(input: &str, out: &mut String) {
    if !input.as_bytes().contains(&b'&') {
        out.push_str(input);
        return;
    }
    let bytes = input.as_bytes();
    out.reserve(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'&' {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != b'&' {
                i += 1;
            }
            out.push_str(&input[start..i]);
            continue;
        }
        if let Some((decoded, consumed)) = decode_one_entity(&input[i..]) {
            match decoded {
                EntityOut::Str(s) => out.push_str(s),
                EntityOut::Char(c) => out.push(c),
            }
            i += consumed;
        } else {
            out.push('&');
            i += 1;
        }
    }
}

/// Decode HTML entities (`&amp;`, `&#123;`, `&#x1F600;`) in `input` with zero per-entity allocations.
pub fn decode_entities(input: &str) -> String {
    if !input.as_bytes().contains(&b'&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    decode_entities_into(input, &mut out);
    out
}

fn decode_one_entity(s: &str) -> Option<(EntityOut, usize)> {
    let bytes = s.as_bytes();
    if bytes.len() < 3 || bytes[0] != b'&' {
        return None;
    }
    if bytes[1] == b'#' {
        let (is_hex, start) = if bytes.len() > 2 && matches!(bytes[2], b'x' | b'X') {
            (true, 3)
        } else {
            (false, 2)
        };
        let mut end = start;
        while end < bytes.len() && end - start < 8 {
            let b = bytes[end];
            if is_hex {
                if !b.is_ascii_hexdigit() {
                    break;
                }
            } else if !b.is_ascii_digit() {
                break;
            }
            end += 1;
        }
        if end == start {
            return None;
        }
        let num_str = &s[start..end];
        let val = u32::from_str_radix(num_str, if is_hex { 16 } else { 10 }).ok()?;
        let consumed = if end < bytes.len() && bytes[end] == b';' {
            end + 1
        } else {
            end
        };
        let ch = if val == 0 {
            char::REPLACEMENT_CHARACTER
        } else if (0x80..=0x9F).contains(&val) {
            WIN1252_C1[(val - 0x80) as usize]
        } else {
            char::from_u32(val).unwrap_or(char::REPLACEMENT_CHARACTER)
        };
        return Some((EntityOut::Char(ch), consumed));
    }

    let mut end = 1;
    while end < bytes.len() && end <= 32 && bytes[end].is_ascii_alphanumeric() {
        end += 1;
    }
    if end == 1 {
        return None;
    }
    let name = &s[1..end];
    let has_semi = end < bytes.len() && bytes[end] == b';';
    if has_semi {
        if let Ok(idx) = NAMED_ENTITIES.binary_search_by_key(&name, |(k, _)| k) {
            return Some((EntityOut::Str(NAMED_ENTITIES[idx].1), end + 1));
        }
        let mut buf = [0u8; 32];
        let len = name.len().min(32);
        for (dst, &src) in buf[..len].iter_mut().zip(name.as_bytes()) {
            *dst = src.to_ascii_lowercase();
        }
        if let Ok(lower) = std::str::from_utf8(&buf[..len])
            && let Ok(idx) = NAMED_ENTITIES.binary_search_by_key(&lower, |(k, _)| k) {
                return Some((EntityOut::Str(NAMED_ENTITIES[idx].1), end + 1));
            }
    } else if matches!(name, "amp" | "lt" | "gt" | "quot" | "nbsp")
        && (end == bytes.len() || bytes[end] != b'=')
            && let Ok(idx) = NAMED_ENTITIES.binary_search_by_key(&name, |(k, _)| k) {
                return Some((EntityOut::Str(NAMED_ENTITIES[idx].1), end));
            }
    None
}

#[inline]
fn is_void_atom(tag: Atom) -> bool {
    matches!(
        tag,
        Atom::AREA
            | Atom::BASE
            | Atom::BR
            | Atom::COL
            | Atom::EMBED
            | Atom::HR
            | Atom::IMG
            | Atom::INPUT
            | Atom::LINK
            | Atom::META
            | Atom::PARAM
            | Atom::SOURCE
            | Atom::TRACK
            | Atom::WBR
    )
}

#[inline]
fn is_raw_text_atom(tag: Atom) -> bool {
    matches!(
        tag,
        Atom::SCRIPT
            | Atom::STYLE
            | Atom::XMP
            | Atom::IFRAME
            | Atom::NOEMBED
            | Atom::NOFRAMES
            | Atom::NOSCRIPT
    )
}

#[inline]
fn is_rcdata_atom(tag: Atom) -> bool {
    matches!(tag, Atom::TITLE | Atom::TEXTAREA)
}

#[inline]
fn closes_p_atom(tag: Atom) -> bool {
    matches!(
        tag,
        Atom::ADDRESS
            | Atom::ARTICLE
            | Atom::ASIDE
            | Atom::BLOCKQUOTE
            | Atom::DETAILS
            | Atom::DIALOG
            | Atom::DD
            | Atom::DIV
            | Atom::DL
            | Atom::DT
            | Atom::FIELDSET
            | Atom::FIGCAPTION
            | Atom::FIGURE
            | Atom::FOOTER
            | Atom::FORM
            | Atom::H1
            | Atom::H2
            | Atom::H3
            | Atom::H4
            | Atom::H5
            | Atom::H6
            | Atom::HEADER
            | Atom::HGROUP
            | Atom::HR
            | Atom::LI
            | Atom::MAIN
            | Atom::NAV
            | Atom::OL
            | Atom::P
            | Atom::PRE
            | Atom::SECTION
            | Atom::TABLE
            | Atom::UL
    )
}

#[inline]
fn is_heading_atom(tag: Atom) -> bool {
    matches!(
        tag,
        Atom::H1 | Atom::H2 | Atom::H3 | Atom::H4 | Atom::H5 | Atom::H6
    )
}

const OPEN_INLINE_CAP: usize = 64;

struct OpenStack {
    inline: [NodeId; OPEN_INLINE_CAP],
    inline_len: usize,
    overflow: Vec<NodeId>,
}

impl OpenStack {
    #[inline]
    fn new(root: NodeId) -> Self {
        let mut inline = [0; OPEN_INLINE_CAP];
        inline[0] = root;
        Self {
            inline,
            inline_len: 1,
            overflow: Vec::new(),
        }
    }

    #[inline]
    fn len(&self) -> usize {
        self.inline_len + self.overflow.len()
    }

    #[inline]
    fn get(&self, idx: usize) -> NodeId {
        if idx < OPEN_INLINE_CAP {
            self.inline[idx]
        } else {
            self.overflow[idx - OPEN_INLINE_CAP]
        }
    }

    #[inline]
    fn last(&self) -> NodeId {
        if let Some(&v) = self.overflow.last() {
            v
        } else {
            self.inline[self.inline_len - 1]
        }
    }

    #[inline]
    fn push(&mut self, id: NodeId, max_open_depth: usize) -> bool {
        let total = self.len();
        if total >= max_open_depth {
            return false;
        }
        if self.inline_len < OPEN_INLINE_CAP {
            self.inline[self.inline_len] = id;
            self.inline_len += 1;
        } else {
            self.overflow.push(id);
        }
        true
    }

    #[inline]
    fn pop(&mut self) {
        if !self.overflow.is_empty() {
            self.overflow.pop();
        } else if self.inline_len > 1 {
            self.inline_len -= 1;
        }
    }

    #[inline]
    fn truncate(&mut self, new_len: usize) {
        if new_len >= self.len() {
            return;
        }
        if new_len <= OPEN_INLINE_CAP {
            self.overflow.clear();
            self.inline_len = new_len;
        } else {
            self.overflow.truncate(new_len - OPEN_INLINE_CAP);
        }
    }

    #[inline]
    fn contains(&self, id: NodeId) -> bool {
        self.inline[..self.inline_len].contains(&id) || self.overflow.contains(&id)
    }
}

/// Parse HTML into a flat-arena `Document` using default `ParseLimits`.
pub fn parse(input: &str) -> Document {
    parse_with_limits(input, ParseLimits::default())
}

/// Parse HTML into a flat-arena `Document` with runtime-configurable `ParseLimits`.
pub fn parse_with_limits(input: &str, limits: ParseLimits) -> Document {
    let limits = limits.normalized();
    let max_nodes = limits.max_nodes;
    let max_open_depth = limits.max_open_depth;
    let max_attrs = limits.max_attrs_per_element;

    let mut doc = Document::with_capacity_for_html(input.len(), max_nodes);
    let mut open = OpenStack::new(doc.root);

    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut head_depth = 0usize;

    while i < len {
        if head_depth != 0 && open.len() <= head_depth {
            head_depth = 0;
        }
        if bytes[i] != b'<' {
            let start = i;
            i = match bytes[i + 1..].iter().position(|&b| b == b'<') {
                Some(rel) => i + 1 + rel,
                None => len,
            };
            let added = push_text_decoded(&mut doc, open.last(), &input[start..i], max_nodes);
            if head_depth == 0 && added > 0 {
                doc.body_text_upper_bound = doc.body_text_upper_bound.saturating_add(added + 1);
            }
            continue;
        }

        if i + 1 >= len {
            push_text_raw(&mut doc, open.last(), "<", max_nodes);
            break;
        }

        if bytes[i..].starts_with(b"<!--") {
            let content_start = i + 4;
            doc.has_comment = true;
            if let Some(rel) = find_bytes(&bytes[content_start..], b"-->") {
                if doc.nodes.len() < max_nodes {
                    let cid = doc.alloc_comment(&input[content_start..content_start + rel]);
                    doc.append_child(open.last(), cid);
                } else {
                    doc.limits_hit.max_nodes = true;
                }
                i = content_start + rel + 3;
            } else {
                if doc.nodes.len() < max_nodes {
                    let cid = doc.alloc_comment(&input[content_start..]);
                    doc.append_child(open.last(), cid);
                } else {
                    doc.limits_hit.max_nodes = true;
                }
                i = len;
            }
            continue;
        }

        if bytes[i..].starts_with(b"<![CDATA[") {
            let content_start = i + 9;
            if let Some(rel) = find_bytes(&bytes[content_start..], b"]]>") {
                push_text_raw(&mut doc, open.last(), &input[content_start..content_start + rel], max_nodes);
                i = content_start + rel + 3;
            } else {
                push_text_raw(&mut doc, open.last(), &input[content_start..], max_nodes);
                i = len;
            }
            continue;
        }

        if bytes[i + 1] == b'!' || bytes[i + 1] == b'?' {
            if let Some(rel) = bytes[i + 2..].iter().position(|&b| b == b'>') {
                i = i + 2 + rel + 1;
            } else {
                i = len;
            }
            continue;
        }

        if bytes[i + 1] == b'/' {
            let mut j = i + 2;
            while j < len && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let name_start = j;
            while j < len
                && !bytes[j].is_ascii_whitespace()
                && bytes[j] != b'>'
                && bytes[j] != b'/'
            {
                j += 1;
            }
            let raw_tag = &input[name_start..j];
            while j < len && bytes[j] != b'>' {
                j += 1;
            }
            i = if j < len { j + 1 } else { len };

            if !raw_tag.is_empty() {
                close_tag(&doc, &mut open, raw_tag);
            }
            continue;
        }

        if !bytes[i + 1].is_ascii_alphabetic() {
            push_text_raw(&mut doc, open.last(), "<", max_nodes);
            i += 1;
            continue;
        }

        let mut j = i + 1;
        while j < len
            && !bytes[j].is_ascii_whitespace()
            && bytes[j] != b'>'
            && bytes[j] != b'/'
        {
            j += 1;
        }
        let tag = doc.intern_atom(&input[i + 1..j]);
        let can_alloc = doc.nodes.len() < max_nodes;
        if !can_alloc {
            doc.limits_hit.max_nodes = true;
        }

        let mut first_attr = NO_ATTR;
        let mut last_attr = NO_ATTR;
        let mut attr_count = 0usize;
        let mut self_closing = false;
        let mut is_ld_json_script = false;
        let is_script_tag = tag == Atom::SCRIPT;

        while j < len {
            while j < len && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j >= len {
                break;
            }
            if bytes[j] == b'>' {
                j += 1;
                break;
            }
            if bytes[j] == b'/' {
                self_closing = true;
                j += 1;
                if j < len && bytes[j] == b'>' {
                    j += 1;
                    break;
                }
                continue;
            }
            let attr_start = j;
            while j < len
                && !bytes[j].is_ascii_whitespace()
                && bytes[j] != b'='
                && bytes[j] != b'>'
                && bytes[j] != b'/'
            {
                j += 1;
            }
            let raw_attr = &input[attr_start..j];
            while j < len && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let raw_val = if j < len && bytes[j] == b'=' {
                j += 1;
                while j < len && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < len && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j];
                    j += 1;
                    let val_start = j;
                    j = match bytes[j..].iter().position(|&b| b == quote) {
                        Some(rel) => j + rel,
                        None => len,
                    };
                    let raw = &input[val_start..j];
                    if j < len {
                        j += 1;
                    }
                    raw
                } else {
                    let val_start = j;
                    while j < len && !bytes[j].is_ascii_whitespace() && bytes[j] != b'>' {
                        j += 1;
                    }
                    &input[val_start..j]
                }
            } else {
                ""
            };
            if can_alloc && !raw_attr.is_empty() && attr_count < max_attrs {
                let attr_name = doc.intern_atom(raw_attr);
                let mut dup_idx = NO_ATTR;
                let mut cur = first_attr;
                while cur != NO_ATTR {
                    let entry = doc.attrs[cur as usize];
                    if entry.key == attr_name || doc.atom_str(entry.key) == doc.atom_str(attr_name)
                    {
                        dup_idx = cur;
                        break;
                    }
                    cur = entry.next;
                }
                if dup_idx != NO_ATTR {
                    if attr_name == Atom::ALT
                        && doc.attrs[dup_idx as usize].val.is_empty()
                        && !raw_val.is_empty()
                    {
                        let start = doc.text_buf.len();
                        decode_entities_into(raw_val, &mut doc.text_buf);
                        doc.attrs[dup_idx as usize].val = TextSpan {
                            start: start as u32,
                            len: (doc.text_buf.len() - start) as u32,
                        };
                    }
                } else {
                    let val_span = if raw_val.is_empty() {
                        TextSpan::EMPTY
                    } else {
                        let start = doc.text_buf.len();
                        decode_entities_into(raw_val, &mut doc.text_buf);
                        TextSpan {
                            start: start as u32,
                            len: (doc.text_buf.len() - start) as u32,
                        }
                    };
                    let val_str = doc.span_str(val_span);
                    let sets_math = !doc.has_math_hint
                        && (attr_name == Atom::DATA_LATEX
                            || attr_name == Atom::DATA_MATH
                            || (attr_name == Atom::CLASS
                                && ascii_contains_ignore_case(val_str, "katex"))
                            || (attr_name == Atom::TYPE
                                && ascii_contains_ignore_case(val_str, "math/tex")));
                    if is_script_tag
                        && attr_name == Atom::TYPE
                        && ascii_contains_ignore_case(val_str, "ld+json")
                    {
                        is_ld_json_script = true;
                    }
                    if sets_math {
                        doc.has_math_hint = true;
                    }
                    let idx = doc.attrs.len() as u32;
                    doc.attrs.push(AttrEntry {
                        key: attr_name,
                        val: val_span,
                        next: NO_ATTR,
                    });
                    if first_attr == NO_ATTR {
                        first_attr = idx;
                    } else {
                        doc.attrs[last_attr as usize].next = idx;
                    }
                    last_attr = idx;
                    attr_count += 1;
                }
            } else if can_alloc && !raw_attr.is_empty() {
                doc.limits_hit.max_attrs_per_element = true;
            }
        }
        i = j;

        let is_table = tag == Atom::TABLE;
        let is_br = tag == Atom::BR;
        let is_base = tag == Atom::BASE;
        let is_math_tag = matches!(tag, Atom::MATH | Atom::MJX_CONTAINER | Atom::ANNOTATION);
        let is_meta = tag == Atom::META;
        let is_head = tag == Atom::HEAD;
        let void = is_void_atom(tag);
        let raw_text = is_raw_text_atom(tag);
        let rcdata = is_rcdata_atom(tag);

        apply_implicit_closes(&doc, &mut open, tag);

        if !can_alloc {
            if !void && !self_closing && (raw_text || rcdata) {
                let (_, next_i) = find_closing_tag(input, i, doc.atom_str(tag));
                i = next_i;
            }
            continue;
        }

        let raw_slice = if !void && !self_closing && (raw_text || rcdata) {
            let (raw_end, next_i) = find_closing_tag(input, i, doc.atom_str(tag));
            let raw = if raw_end > i { &input[i..raw_end] } else { "" };
            i = next_i;
            Some(raw)
        } else {
            None
        };

        if is_table {
            doc.has_table = true;
        }
        if is_br {
            doc.has_br = true;
        }
        if is_base {
            doc.has_base = true;
        }
        if is_math_tag {
            doc.has_math_hint = true;
        }
        if is_meta {
            doc.has_meta = true;
            if doc.head.map(|h| !open.contains(h)).unwrap_or(true) {
                doc.has_body_meta_or_ldjson = true;
            }
        } else if is_script_tag && is_ld_json_script {
            doc.has_ld_json = true;
            if doc.head.map(|h| !open.contains(h)).unwrap_or(true) {
                doc.has_body_meta_or_ldjson = true;
            }
        }

        let parent = open.last();
        let eid = doc.alloc_element_raw(tag, first_attr, last_attr);
        doc.append_child(parent, eid);
        if is_head && doc.head.is_none() {
            doc.head = Some(eid);
            head_depth = open.len();
        }

        if void || self_closing {
            continue;
        }

        if let Some(raw) = raw_slice {
            if !raw.is_empty() {
                if rcdata {
                    push_text_decoded(&mut doc, eid, raw, max_nodes);
                } else {
                    push_text_raw(&mut doc, eid, raw, max_nodes);
                }
            }
            continue;
        }

        if !open.push(eid, max_open_depth) {
            doc.limits_hit.max_open_depth = true;
        } else if open.len() > doc.max_depth_seen {
            doc.max_depth_seen = open.len();
        }
    }

    doc
}

fn push_text_raw(doc: &mut Document, parent: NodeId, text: &str, max_nodes: usize) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = doc.nodes[parent].last_child()
        && let NodeKind::Text(span) = doc.nodes[last].kind {
            if (span.start as usize) + (span.len as usize) == doc.text_buf.len() {
                doc.text_buf.push_str(text);
                if let NodeKind::Text(ref mut s) = doc.nodes[last].kind {
                    s.len = (doc.text_buf.len() - span.start as usize) as u32;
                }
                return;
            } else {
                let mut combined = String::with_capacity(span.len as usize + text.len());
                combined.push_str(doc.span_str(span));
                combined.push_str(text);
                let new_span = doc.push_span(&combined);
                doc.nodes[last].kind = NodeKind::Text(new_span);
                return;
            }
        }
    if doc.nodes.len() >= max_nodes {
        doc.limits_hit.max_nodes = true;
        return;
    }
    let tid = doc.alloc_text(text);
    doc.append_child(parent, tid);
}

fn push_text_decoded(doc: &mut Document, parent: NodeId, raw: &str, max_nodes: usize) -> usize {
    if raw.is_empty() {
        return 0;
    }
    if let Some(last) = doc.nodes[parent].last_child()
        && let NodeKind::Text(span) = doc.nodes[last].kind {
            if (span.start as usize) + (span.len as usize) == doc.text_buf.len() {
                let before = doc.text_buf.len();
                decode_entities_into(raw, &mut doc.text_buf);
                let added = doc.text_buf.len() - before;
                if let NodeKind::Text(ref mut s) = doc.nodes[last].kind {
                    s.len = (doc.text_buf.len() - span.start as usize) as u32;
                }
                return added;
            } else {
                let mut combined = String::with_capacity(span.len as usize + raw.len());
                combined.push_str(doc.span_str(span));
                let before = combined.len();
                decode_entities_into(raw, &mut combined);
                let added = combined.len() - before;
                let new_span = doc.push_span(&combined);
                doc.nodes[last].kind = NodeKind::Text(new_span);
                return added;
            }
        }
    if doc.nodes.len() >= max_nodes {
        doc.limits_hit.max_nodes = true;
        return 0;
    }
    let start = doc.text_buf.len();
    decode_entities_into(raw, &mut doc.text_buf);
    let len = doc.text_buf.len() - start;
    if len > 0 {
        let tid = doc.alloc(NodeKind::Text(TextSpan {
            start: start as u32,
            len: len as u32,
        }));
        doc.append_child(parent, tid);
    }
    len
}

fn apply_implicit_closes(doc: &Document, open: &mut OpenStack, tag: Atom) {
    if tag == Atom::BODY {
        pop_if_top(doc, open, Atom::HEAD);
        return;
    }
    if closes_p_atom(tag) {
        pop_any_in_scope(
            doc,
            open,
            &[Atom::P],
            &[
                Atom::TABLE,
                Atom::UL,
                Atom::OL,
                Atom::ARTICLE,
                Atom::SECTION,
                Atom::MAIN,
                Atom::BODY,
            ],
        );
    }
    match tag {
        Atom::LI => pop_any_in_scope(doc, open, &[Atom::LI], &[Atom::UL, Atom::OL, Atom::MENU]),
        Atom::DT | Atom::DD => {
            pop_any_in_scope(doc, open, &[Atom::DT, Atom::DD], &[Atom::DL]);
        }
        Atom::OPTION => {
            pop_any_in_scope(doc, open, &[Atom::OPTION], &[Atom::SELECT, Atom::OPTGROUP])
        }
        Atom::OPTGROUP => {
            pop_any_in_scope(doc, open, &[Atom::OPTION, Atom::OPTGROUP], &[Atom::SELECT]);
        }
        Atom::TR => {
            pop_any_in_scope(
                doc,
                open,
                &[Atom::TD, Atom::TH, Atom::TR],
                &[Atom::TABLE, Atom::THEAD, Atom::TBODY, Atom::TFOOT],
            );
        }
        Atom::TD | Atom::TH => {
            pop_any_in_scope(doc, open, &[Atom::TD, Atom::TH], &[Atom::TR, Atom::TABLE]);
        }
        Atom::THEAD | Atom::TBODY | Atom::TFOOT => {
            pop_any_in_scope(
                doc,
                open,
                &[
                    Atom::TD,
                    Atom::TH,
                    Atom::TR,
                    Atom::THEAD,
                    Atom::TBODY,
                    Atom::TFOOT,
                ],
                &[Atom::TABLE],
            );
        }
        t if is_heading_atom(t) => {
            if open.len() > 1
                && let Some(top_tag) = doc.tag_atom(open.last())
                && is_heading_atom(top_tag)
            {
                open.pop();
            }
        }
        _ => {}
    }
}

fn pop_if_top(doc: &Document, open: &mut OpenStack, target: Atom) {
    if open.len() > 1 && doc.tag_atom(open.last()) == Some(target) {
        open.pop();
    }
}

fn pop_any_in_scope(doc: &Document, open: &mut OpenStack, targets: &[Atom], barriers: &[Atom]) {
    for idx in (1..open.len()).rev() {
        if let Some(t) = doc.tag_atom(open.get(idx)) {
            if targets.contains(&t) {
                open.truncate(idx);
                return;
            }
            if barriers.contains(&t) {
                return;
            }
        }
    }
}

fn close_tag(doc: &Document, open: &mut OpenStack, raw_tag: &str) {
    let stack_len = open.len();
    if stack_len <= 1 {
        return;
    }
    // 99% fast path: closing tag matches top of open element stack directly.
    if let Some(top) = doc.tag(open.last())
        && (top == raw_tag || top.eq_ignore_ascii_case(raw_tag))
    {
        open.pop();
        return;
    }
    let barriers: &[Atom] = if raw_tag.eq_ignore_ascii_case("td")
        || raw_tag.eq_ignore_ascii_case("th")
        || raw_tag.eq_ignore_ascii_case("tr")
        || raw_tag.eq_ignore_ascii_case("thead")
        || raw_tag.eq_ignore_ascii_case("tbody")
        || raw_tag.eq_ignore_ascii_case("tfoot")
    {
        &[Atom::TABLE]
    } else if raw_tag.eq_ignore_ascii_case("li") {
        &[Atom::UL, Atom::OL]
    } else if raw_tag.eq_ignore_ascii_case("p") {
        &[Atom::TABLE, Atom::ARTICLE, Atom::SECTION, Atom::MAIN, Atom::BODY]
    } else {
        &[]
    };
    for idx in (1..stack_len - 1).rev() {
        let nid = open.get(idx);
        if let NodeKind::Element(e) = doc.nodes[nid].kind {
            let t = doc.atom_str(e.tag);
            if t == raw_tag || t.eq_ignore_ascii_case(raw_tag) {
                open.truncate(idx);
                return;
            }
            if !barriers.is_empty() && barriers.contains(&e.tag) {
                return;
            }
        }
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    let first = needle[0];
    let mut i = 0;
    let limit = haystack.len() - needle.len();
    while i <= limit {
        if haystack[i] == first && &haystack[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_closing_tag(input: &str, start: usize, tag: &str) -> (usize, usize) {
    let bytes = input.as_bytes();
    let tag_bytes = tag.as_bytes();
    let mut i = start;
    while i + 2 + tag_bytes.len() <= bytes.len() {
        if bytes[i] == b'<' && bytes[i + 1] == b'/' {
            let name_start = i + 2;
            let name_end = name_start + tag_bytes.len();
            if bytes[name_start..name_end].eq_ignore_ascii_case(tag_bytes)
                && (name_end == bytes.len()
                    || bytes[name_end] == b'>'
                    || bytes[name_end].is_ascii_whitespace()
                    || bytes[name_end] == b'/')
                {
                    let mut close_gt = name_end;
                    while close_gt < bytes.len() && bytes[close_gt] != b'>' {
                        close_gt += 1;
                    }
                    let next = if close_gt < bytes.len() {
                        close_gt + 1
                    } else {
                        bytes.len()
                    };
                    return (i, next);
                }
        }
        i += 1;
    }
    (bytes.len(), bytes.len())
}
