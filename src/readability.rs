//! Zero-dependency Mozilla Readability article extractor (replaces `readability-cli`),
//! optimized for O(N) single-pass scoring with zero per-node String allocations.

use crate::dom::{
    ascii_contains_ignore_case, collapse_whitespace, count_text_len_only, count_text_stats,
    count_text_stats_and_local, escape_html_attr, escape_html_text, style_has_decl, Atom,
    Document, NodeId, NodeKind, SmallStack, NO_ATTR,
};
use crate::html;
use crate::json::{self, JsonValue};
use crate::standardize;
use crate::url;

const FLAG_STRIP_UNLIKELYS: u8 = 0x1;
const FLAG_WEIGHT_CLASSES: u8 = 0x2;
const FLAG_CLEAN_CONDITIONALLY: u8 = 0x4;

#[derive(Debug, Clone)]
pub struct ReadabilityOptions {
    pub base_url: String,
    pub keep_classes: bool,
    pub char_threshold: usize,
    pub keep_low_confidence: bool,
    pub check_readerable: bool,
    pub parse_limits: html::ParseLimits,
}

impl Default for ReadabilityOptions {
    fn default() -> Self {
        Self {
            base_url: String::new(),
            keep_classes: false,
            char_threshold: 500,
            keep_low_confidence: true,
            check_readerable: false,
            parse_limits: html::ParseLimits::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Article {
    pub title: String,
    pub byline: Option<String>,
    pub excerpt: Option<String>,
    pub site_name: Option<String>,
    pub lang: Option<String>,
    pub dir: Option<String>,
    pub published_time: Option<String>,
    pub html_content: String,
    pub text_content: String,
    pub length: usize,
}

impl Article {
    /// Standalone HTML document matching `readability-cli` default output (including `<title>`).
    pub fn to_standalone_html(&self) -> String {
        let mut out = String::with_capacity(self.html_content.len() + 256);
        out.push_str("<!DOCTYPE html>\n<html");
        if let Some(ref lang) = self.lang
            && !lang.is_empty() {
                out.push_str(" lang=\"");
                escape_html_attr(lang, &mut out);
                out.push('"');
            }
        if let Some(ref dir) = self.dir
            && !dir.is_empty() {
                out.push_str(" dir=\"");
                escape_html_attr(dir, &mut out);
                out.push('"');
            }
        out.push_str(">\n<head>\n<meta charset=\"utf-8\">\n<title>");
        escape_html_text(&self.title, &mut out);
        out.push_str("</title>\n</head>\n<body>\n");
        out.push_str(&self.html_content);
        out.push_str("\n</body>\n</html>\n");
        out
    }

    /// JSON representation matching `readability-cli --json` field names (`html-content`, `text-content`, etc.).
    pub fn to_json_value(&self) -> JsonValue {
        let opt_str = |o: &Option<String>| match o {
            Some(s) if !s.is_empty() => JsonValue::String(s.clone()),
            _ => JsonValue::Null,
        };
        JsonValue::Object(vec![
            ("title".to_string(), JsonValue::String(self.title.clone())),
            ("byline".to_string(), opt_str(&self.byline)),
            ("dir".to_string(), opt_str(&self.dir)),
            ("lang".to_string(), opt_str(&self.lang)),
            ("excerpt".to_string(), opt_str(&self.excerpt)),
            ("siteName".to_string(), opt_str(&self.site_name)),
            ("publishedTime".to_string(), opt_str(&self.published_time)),
            ("length".to_string(), JsonValue::Number(self.length.to_string())),
            (
                "html-content".to_string(),
                JsonValue::String(self.html_content.clone()),
            ),
            (
                "text-content".to_string(),
                JsonValue::String(self.text_content.clone()),
            ),
        ])
    }
}

#[derive(Default, Clone)]
struct Metadata {
    title: String,
    byline: Option<String>,
    excerpt: Option<String>,
    site_name: Option<String>,
    lang: Option<String>,
    dir: Option<String>,
    published_time: Option<String>,
}

const MEDIA_ATOMS: &[Atom] = &[
    Atom::IMG,
    Atom::PICTURE,
    Atom::VIDEO,
    Atom::AUDIO,
    Atom::PRE,
];

const LI_ATOMS: &[Atom] = &[Atom::LI];

/// Lowercase `s` into a stack buffer (zero heap alloc for strings <= 256 B) and run `f`.
#[inline]
fn with_lower_bytes<R>(s: &str, f: impl FnOnce(&[u8]) -> R) -> R {
    let raw = s.as_bytes();
    if !raw.iter().any(|b| b.is_ascii_uppercase()) {
        return f(raw);
    }
    if raw.len() <= 256 {
        let mut buf = [0u8; 256];
        for (dst, &src) in buf[..raw.len()].iter_mut().zip(raw) {
            *dst = src.to_ascii_lowercase();
        }
        f(&buf[..raw.len()])
    } else {
        let lower = s.to_ascii_lowercase();
        f(lower.as_bytes())
    }
}

macro_rules! bytes_any_prefix {
    ($b:expr, $( $ch:literal => [ $( $pat:literal ),+ $(,)? ] ),+ $(,)?) => {{
        let b: &[u8] = $b;
        let mut i = 0;
        let mut found = false;
        while i < b.len() {
            let rem = &b[i..];
            let m = match b[i] {
                $( $ch => $( rem.starts_with($pat) )||+, )+
                _ => false,
            };
            if m {
                found = true;
                break;
            }
            i += 1;
        }
        found
    }};
}

#[inline]
fn bytes_is_unlikely(b: &[u8]) -> bool {
    bytes_any_prefix!(b,
        b'-' => [b"-ad-"],
        b'a' => [b"ai2html", b"ad-break", b"agegate"],
        b'b' => [b"banner", b"breadcrumbs"],
        b'c' => [b"combx", b"comment", b"community", b"cover-wrap"],
        b'd' => [b"disqus"],
        b'e' => [b"extra"],
        b'f' => [b"footer"],
        b'g' => [b"gdpr"],
        b'h' => [b"header"],
        b'l' => [b"legends"],
        b'm' => [b"menu"],
        b'p' => [b"pagination", b"pager", b"popup"],
        b'r' => [b"related", b"remark", b"replies", b"rss"],
        b's' => [b"shoutbox", b"sidebar", b"skyscraper", b"social", b"sponsor", b"supplemental"],
        b'y' => [b"yom-remote"],
    )
}

#[inline]
fn bytes_is_ok_maybe(b: &[u8]) -> bool {
    let mut i = 0;
    while i < b.len() {
        let rem = &b[i..];
        let matched = match b[i] {
            b'a' => {
                rem.starts_with(b"article")
                    || (rem.starts_with(b"and")
                        && (i == 0 || !b[i - 1].is_ascii_alphanumeric())
                        && (i + 3 == b.len() || !b[i + 3].is_ascii_alphanumeric()))
            }
            b'b' => {
                rem.starts_with(b"body")
                    && !(i >= 8 && b[..i].ends_with(b"comment-"))
                    && !(i >= 8 && b[..i].ends_with(b"comment_"))
            }
            b'c' => rem.starts_with(b"column") || rem.starts_with(b"content"),
            b'm' => rem.starts_with(b"main"),
            b's' => rem.starts_with(b"shadow"),
            _ => false,
        };
        if matched {
            return true;
        }
        i += 1;
    }
    false
}

#[inline]
fn bytes_is_positive(b: &[u8]) -> bool {
    bytes_any_prefix!(b,
        b'a' => [b"article"],
        b'b' => [b"body", b"blog"],
        b'c' => [b"content"],
        b'e' => [b"entry"],
        b'h' => [b"hentry", b"h-entry"],
        b'm' => [b"main"],
        b'p' => [b"page", b"pagination", b"post"],
        b's' => [b"story"],
        b't' => [b"text"],
    )
}

#[inline]
fn bytes_is_negative(b: &[u8]) -> bool {
    let mut i = 0;
    while i < b.len() {
        let rem = &b[i..];
        let matched = match b[i] {
            b'-' => rem.starts_with(b"-ad-"),
            b'b' => rem.starts_with(b"banner"),
            b'c' => rem.starts_with(b"combx") || rem.starts_with(b"comment") || rem.starts_with(b"com-") || rem.starts_with(b"contact"),
            b'f' => rem.starts_with(b"foot"),
            b'g' => rem.starts_with(b"gdpr"),
            b'h' => {
                rem.starts_with(b"hidden")
                    || (rem.starts_with(b"hid")
                        && (i == 0 || !b[i - 1].is_ascii_alphanumeric())
                        && (i + 3 == b.len() || !b[i + 3].is_ascii_alphanumeric()))
            }
            b'm' => rem.starts_with(b"masthead") || rem.starts_with(b"media") || rem.starts_with(b"meta"),
            b'o' => rem.starts_with(b"outbrain"),
            b'p' => rem.starts_with(b"promo"),
            b'r' => rem.starts_with(b"related"),
            b's' => rem.starts_with(b"scroll") || rem.starts_with(b"share") || rem.starts_with(b"shoutbox") || rem.starts_with(b"sidebar") || rem.starts_with(b"skyscraper") || rem.starts_with(b"sponsor") || rem.starts_with(b"shopping"),
            b't' => rem.starts_with(b"tags"),
            b'w' => rem.starts_with(b"widget"),
            _ => false,
        };
        if matched {
            return true;
        }
        i += 1;
    }
    false
}

#[inline]
fn class_id_is_unlikely(cls: &str, id_attr: &str) -> bool {
    if cls.is_empty() && id_attr.is_empty() {
        return false;
    }
    let (cls_un, cls_ok) = if cls.is_empty() {
        (false, false)
    } else {
        with_lower_bytes(cls, |b| {
            let un = bytes_is_unlikely(b);
            let ok = if un { bytes_is_ok_maybe(b) } else { false };
            (un, ok)
        })
    };
    if cls_ok {
        return false;
    }
    if id_attr.is_empty() {
        return cls_un;
    }
    with_lower_bytes(id_attr, |b| {
        let unlikely = cls_un || bytes_is_unlikely(b);
        if !unlikely {
            return false;
        }
        if bytes_is_ok_maybe(b) {
            return false;
        }
        if !cls.is_empty() && !cls_un && with_lower_bytes(cls, bytes_is_ok_maybe) {
            return false;
        }
        true
    })
}

#[inline]
fn node_is_unlikely(doc: &Document, id: NodeId) -> bool {
    let NodeKind::Element(e) = doc.nodes[id].kind else {
        return false;
    };
    if e.first_attr == NO_ATTR {
        return false;
    }
    let mut cls = "";
    let mut id_attr = "";
    let mut cur = e.first_attr;
    while cur != NO_ATTR {
        let entry = doc.attrs[cur as usize];
        if entry.key == Atom::CLASS && cls.is_empty() {
            cls = doc.span_str(entry.val);
        } else if entry.key == Atom::ID && id_attr.is_empty() {
            id_attr = doc.span_str(entry.val);
        }
        cur = entry.next;
    }
    class_id_is_unlikely(cls, id_attr)
}

#[inline]
fn node_is_share_attrs(doc: &Document, first_attr: u32) -> bool {
    let mut cur = first_attr;
    while cur != NO_ATTR {
        let entry = doc.attrs[cur as usize];
        if (entry.key == Atom::CLASS || entry.key == Atom::ID)
            && ascii_contains_ignore_case(doc.span_str(entry.val), "share")
        {
            return true;
        }
        cur = entry.next;
    }
    false
}

/// Single-pass attribute check for `grab_article`: visibility + ARIA chrome role + unlikely class/id.
#[inline]
fn grab_attrs_drop(doc: &Document, first_attr: u32, check_unlikely: bool) -> bool {
    let mut cls = "";
    let mut id_attr = "";
    let mut cur = first_attr;
    while cur != NO_ATTR {
        let entry = doc.attrs[cur as usize];
        match entry.key {
            Atom::HIDDEN => return true,
            Atom::ARIA_HIDDEN if doc.span_str(entry.val) == "true" => return true,
            Atom::STYLE => {
                let s = doc.span_str(entry.val);
                if style_has_decl(s, "display:none") || style_has_decl(s, "visibility:hidden") {
                    return true;
                }
            }
            Atom::ROLE
                if matches!(
                    doc.span_str(entry.val),
                    "menu"
                        | "menubar"
                        | "complementary"
                        | "navigation"
                        | "alert"
                        | "alertdialog"
                        | "dialog"
                ) =>
            {
                return true;
            }
            Atom::CLASS if check_unlikely && cls.is_empty() => {
                cls = doc.span_str(entry.val);
            }
            Atom::ID if check_unlikely && id_attr.is_empty() => {
                id_attr = doc.span_str(entry.val);
            }
            _ => {}
        }
        cur = entry.next;
    }
    check_unlikely
        && (standardize::is_clutter_exact_id(id_attr) || class_id_is_unlikely(cls, id_attr))
}

fn is_video_embed_src(src: &str) -> bool {
    ascii_contains_ignore_case(src, "youtube.com")
        || ascii_contains_ignore_case(src, "youtube-nocookie.com")
        || ascii_contains_ignore_case(src, "youtu.be")
        || ascii_contains_ignore_case(src, "vimeo.com")
        || ascii_contains_ignore_case(src, "dailymotion.com")
        || ascii_contains_ignore_case(src, "twitch.tv")
}

/// Faithful port of Mozilla Readability's `isProbablyReaderable(doc)` pre-check (O(1) space).
pub fn is_probably_readerable(doc: &Document) -> bool {
    const MIN_CONTENT_LENGTH: usize = 140;
    const MIN_SCORE: f64 = 20.0;

    let mut score = 0.0;
    let mut cur = doc.nodes[doc.root].first_child();
    while let Some(id) = cur {
        if !doc.is_live(id) {
            cur = doc.next_after_subtree(id, doc.root);
            continue;
        }
        if let NodeKind::Element(e) = doc.nodes[id].kind {
            if e.first_attr != NO_ATTR && !is_probably_visible(doc, id) {
                cur = doc.next_after_subtree(id, doc.root);
                continue;
            }
            let candidate = match e.tag {
                Atom::P | Atom::PRE => !doc.has_ancestor_atom(id, LI_ATOMS),
                Atom::DIV => {
                    let mut has_br = false;
                    let mut ch = doc.nodes[id].first_child();
                    while let Some(c) = ch {
                        if doc.is_live(c) && doc.tag_atom(c) == Some(Atom::BR) {
                            has_br = true;
                            break;
                        }
                        ch = doc.nodes[c].next_sibling();
                    }
                    has_br
                }
                _ => false,
            };
            if candidate && !node_is_unlikely(doc, id) {
                let text_len = doc.normalized_text_len(id);
                if text_len >= MIN_CONTENT_LENGTH {
                    score += ((text_len - MIN_CONTENT_LENGTH) as f64).sqrt();
                    if score > MIN_SCORE {
                        return true;
                    }
                }
            }
        }
        cur = doc.next_in_subtree(id, doc.root, true);
    }
    false
}

/// Extract main readable article directly from an owned `Document` with zero clone on Pass 1.
/// Only falls back to re-parsing `html_str` if Pass 1 yields fewer than `opts.char_threshold` chars.
pub fn extract_article_doc_owned(
    first_doc: Document,
    html_str: &str,
    opts: &ReadabilityOptions,
) -> Option<(Document, NodeId, String, usize)> {
    if opts.check_readerable && !is_probably_readerable(&first_doc) {
        return None;
    }

    let base_url = crate::clean::resolve_base_url(&first_doc, &opts.base_url);

    let meta = extract_metadata(&first_doc);
    let (doc, article_root, text_len) =
        run_passes_owned(first_doc, html_str, &meta, &base_url, opts)?;
    Some((doc, article_root, meta.title, text_len))
}

/// Extract main readable article directly from an already-parsed `Document`,
/// returning `(article_doc, article_root, title, text_len)` without serializing or re-parsing HTML.
pub fn extract_article_doc(
    base_doc: &Document,
    opts: &ReadabilityOptions,
) -> Option<(Document, NodeId, String, usize)> {
    if opts.check_readerable && !is_probably_readerable(base_doc) {
        return None;
    }

    let base_url = crate::clean::resolve_base_url(base_doc, &opts.base_url);

    let meta = extract_metadata(base_doc);
    let (doc, article_root, text_len) = run_passes(base_doc, None, &meta, &base_url, opts)?;
    Some((doc, article_root, meta.title, text_len))
}

/// Extract main readable article from HTML.
pub fn extract(html_str: &str, opts: &ReadabilityOptions) -> Option<Article> {
    extract_with_report(html_str, opts).0
}

/// Extract main readable article from HTML, also reporting any parser `LimitHits`.
pub fn extract_with_report(
    html_str: &str,
    opts: &ReadabilityOptions,
) -> (Option<Article>, crate::dom::LimitHits) {
    let base_doc = html::parse_with_limits(html_str, opts.parse_limits);
    let mut hits = base_doc.limits_hit;
    if opts.check_readerable && !is_probably_readerable(&base_doc) {
        return (None, hits);
    }

    let base_url = crate::clean::resolve_base_url(&base_doc, &opts.base_url);

    let meta = extract_metadata(&base_doc);
    let Some((doc, article_root, _)) =
        run_passes_owned(base_doc, html_str, &meta, &base_url, opts)
    else {
        return (None, hits);
    };
    hits.merge(doc.limits_hit);

    let html_content = doc.serialize_node(article_root);
    let text_content = doc.normalized_text(article_root);
    let excerpt = meta.excerpt.or_else(|| {
        doc.find_first_atom(article_root, Atom::P)
            .map(|p| doc.normalized_text(p))
            .filter(|s| !s.is_empty())
    });

    (
        Some(Article {
            title: meta.title,
            byline: meta.byline,
            excerpt,
            site_name: meta.site_name,
            lang: meta.lang,
            dir: meta.dir,
            published_time: meta.published_time,
            html_content,
            length: text_content.chars().count(),
            text_content,
        }),
        hits,
    )
}

fn run_passes_owned(
    first_doc: Document,
    html_str: &str,
    meta: &Metadata,
    base_url: &str,
    opts: &ReadabilityOptions,
) -> Option<(Document, NodeId, usize)> {
    let flag_passes: [u8; 4] = [
        FLAG_STRIP_UNLIKELYS | FLAG_WEIGHT_CLASSES | FLAG_CLEAN_CONDITIONALLY,
        FLAG_WEIGHT_CLASSES | FLAG_CLEAN_CONDITIONALLY,
        FLAG_CLEAN_CONDITIONALLY,
        0,
    ];

    let mut best: Option<(usize, Document, NodeId)> = None;
    let mut owned = Some(first_doc);
    let mut fallback_base: Option<Document> = None;

    for (idx, &flags) in flag_passes.iter().enumerate() {
        let mut doc = if let Some(d) = owned.take() {
            d
        } else {
            let base = fallback_base
                .get_or_insert_with(|| html::parse_with_limits(html_str, opts.parse_limits));
            if idx + 1 == flag_passes.len() {
                fallback_base.take().unwrap()
            } else {
                base.clone()
            }
        };
        standardize::standardize_pre_clean(&mut doc);
        if doc.has_br {
            prep_document(&mut doc);
        }
        if let Some(article_root) = grab_article(&mut doc, flags) {
            let text_len = prep_article(
                &mut doc,
                article_root,
                meta,
                flags,
                base_url,
                opts.keep_classes,
            );
            if text_len >= opts.char_threshold {
                best = Some((text_len, doc, article_root));
                break;
            }
            if best.as_ref().map(|(l, _, _)| text_len > *l).unwrap_or(true) && text_len > 0 {
                best = Some((text_len, doc, article_root));
            }
        }
    }

    let (text_len, doc, article_root) = best?;
    if !opts.keep_low_confidence && text_len < opts.char_threshold {
        return None;
    }
    Some((doc, article_root, text_len))
}

fn run_passes(
    base_doc: &Document,
    mut owned_first: Option<Document>,
    meta: &Metadata,
    base_url: &str,
    opts: &ReadabilityOptions,
) -> Option<(Document, NodeId, usize)> {
    let flag_passes: [u8; 4] = [
        FLAG_STRIP_UNLIKELYS | FLAG_WEIGHT_CLASSES | FLAG_CLEAN_CONDITIONALLY,
        FLAG_WEIGHT_CLASSES | FLAG_CLEAN_CONDITIONALLY,
        FLAG_CLEAN_CONDITIONALLY,
        0,
    ];

    let mut best: Option<(usize, Document, NodeId)> = None;

    for &flags in &flag_passes {
        let mut doc = owned_first.take().unwrap_or_else(|| base_doc.clone());
        standardize::standardize_pre_clean(&mut doc);
        if doc.has_br {
            prep_document(&mut doc);
        }
        if let Some(article_root) = grab_article(&mut doc, flags) {
            let text_len = prep_article(
                &mut doc,
                article_root,
                meta,
                flags,
                base_url,
                opts.keep_classes,
            );
            if text_len >= opts.char_threshold {
                best = Some((text_len, doc, article_root));
                break;
            }
            if best.as_ref().map(|(l, _, _)| text_len > *l).unwrap_or(true) && text_len > 0 {
                best = Some((text_len, doc, article_root));
            }
        }
    }

    let (text_len, doc, article_root) = best?;
    if !opts.keep_low_confidence && text_len < opts.char_threshold {
        return None;
    }
    Some((doc, article_root, text_len))
}

/// Zero-HashMap priority slots for metadata extraction (lower rank wins; first wins on tie).
struct MetaSlots {
    title: (u8, Option<String>),
    byline: (u8, Option<String>),
    excerpt: (u8, Option<String>),
    site_name: (u8, Option<String>),
    published_time: (u8, Option<String>),
}

impl Default for MetaSlots {
    fn default() -> Self {
        Self {
            title: (u8::MAX, None),
            byline: (u8::MAX, None),
            excerpt: (u8::MAX, None),
            site_name: (u8::MAX, None),
            published_time: (u8::MAX, None),
        }
    }
}

impl MetaSlots {
    #[inline]
    fn set_slot(slot: &mut (u8, Option<String>), rank: u8, val: &str) {
        if rank < slot.0 {
            let s = collapse_whitespace(val);
            if !s.is_empty() {
                *slot = (rank, Some(s));
            }
        }
    }

    #[inline]
    fn set_slot_jsonld(slot: &mut (u8, Option<String>), rank: u8, val: &str) {
        if rank < slot.0 {
            if val.as_bytes().contains(&b'&') {
                Self::set_slot(slot, rank, &html::decode_entities(val));
            } else {
                Self::set_slot(slot, rank, val);
            }
        }
    }

    fn record_key(&mut self, key: &str, val: &str) {
        with_lower_bytes(key, |kb| match kb {
            b"jsonld:title" => Self::set_slot(&mut self.title, 0, val),
            b"dc:title" => Self::set_slot(&mut self.title, 1, val),
            b"dcterm:title" => Self::set_slot(&mut self.title, 2, val),
            b"og:title" => Self::set_slot(&mut self.title, 3, val),
            b"weibo:article:title" => Self::set_slot(&mut self.title, 4, val),
            b"weibo:webpage:title" => Self::set_slot(&mut self.title, 5, val),
            b"title" => Self::set_slot(&mut self.title, 6, val),
            b"twitter:title" => Self::set_slot(&mut self.title, 7, val),

            b"jsonld:byline" => Self::set_slot(&mut self.byline, 0, val),
            b"dc:creator" => Self::set_slot(&mut self.byline, 1, val),
            b"dcterm:creator" => Self::set_slot(&mut self.byline, 2, val),
            b"author" => Self::set_slot(&mut self.byline, 3, val),

            b"jsonld:excerpt" => Self::set_slot(&mut self.excerpt, 0, val),
            b"dc:description" => Self::set_slot(&mut self.excerpt, 1, val),
            b"dcterm:description" => Self::set_slot(&mut self.excerpt, 2, val),
            b"og:description" => Self::set_slot(&mut self.excerpt, 3, val),
            b"twitter:description" => Self::set_slot(&mut self.excerpt, 4, val),
            b"description" => Self::set_slot(&mut self.excerpt, 5, val),

            b"og:site_name" => Self::set_slot(&mut self.site_name, 0, val),
            b"jsonld:site_name" => Self::set_slot(&mut self.site_name, 1, val),

            b"jsonld:published_time" => Self::set_slot(&mut self.published_time, 0, val),
            b"article:published_time" => Self::set_slot(&mut self.published_time, 1, val),
            b"og:published_time" => Self::set_slot(&mut self.published_time, 2, val),
            _ => {}
        });
    }
}

fn extract_metadata(doc: &Document) -> Metadata {
    let mut meta = Metadata::default();
    let mut slots = MetaSlots::default();

    if let Some(html_el) = doc.find_first_tag(doc.root, "html") {
        if let Some(lang) = doc.attr(html_el, "lang") {
            let l = lang.trim();
            if !l.is_empty() {
                meta.lang = Some(l.to_string());
            }
        }
        if let Some(dir) = doc.attr(html_el, "dir") {
            let d = dir.trim();
            if !d.is_empty() {
                meta.dir = Some(d.to_string());
            }
        }
    }

    if doc.has_meta || doc.has_ld_json {
        // When all <meta> and ld+json live in <head>, scan ONLY <head> (~5 nodes vs 20,000!)
        let scan_root = if !doc.has_body_meta_or_ldjson {
            doc.head.unwrap_or(doc.root)
        } else {
            doc.root
        };
        let mut cur = doc.nodes[scan_root].first_child();
        while let Some(id) = cur {
            if !doc.is_live(id) {
                cur = doc.next_after_subtree(id, scan_root);
                continue;
            }
            match doc.tag(id) {
                Some("script") => {
                    if doc.has_ld_json
                        && doc
                            .attr(id, "type")
                            .map(|t| ascii_contains_ignore_case(t, "ld+json"))
                            .unwrap_or(false)
                    {
                        let raw = doc.collect_text(id, "");
                        if let Ok(val) = json::parse(raw.trim()) {
                            extract_json_ld(&val, &mut slots);
                        }
                    }
                    cur = doc.next_after_subtree(id, scan_root);
                    continue;
                }
                Some("meta") => {
                    if let Some(content) = doc.attr(id, "content")
                        && !content.trim().is_empty() {
                            if let Some(prop) = doc.attr(id, "property") {
                                for p in prop.split_ascii_whitespace() {
                                    slots.record_key(p, content);
                                }
                            }
                            if let Some(name) = doc.attr(id, "name") {
                                slots.record_key(name, content);
                            }
                        }
                    cur = doc.next_after_subtree(id, scan_root);
                    continue;
                }
                _ => {}
            }
            cur = doc.next_in_subtree(id, scan_root, true);
        }
    }

    meta.title = slots
        .title
        .1
        .unwrap_or_else(|| get_article_title(doc));
    meta.byline = slots.byline.1;
    meta.excerpt = slots.excerpt.1;
    meta.site_name = slots.site_name.1;
    meta.published_time = slots.published_time.1;

    meta
}

fn extract_json_ld(val: &JsonValue, out: &mut MetaSlots) {
    // Modern 2025-2026 CMSs (WordPress/Yoast, Astro, Substack, NYTimes) nest schema.org
    // Article/NewsArticle/BlogPosting nodes inside a top-level `@graph` array.
    if let Some(JsonValue::Array(graph)) = val.get("@graph") {
        for item in graph {
            extract_json_ld_node(item, out);
        }
    }
    match val {
        JsonValue::Object(_) => extract_json_ld_node(val, out),
        JsonValue::Array(arr) => {
            for item in arr {
                extract_json_ld_node(item, out);
            }
        }
        _ => {}
    }
}

fn extract_json_ld_node(obj: &JsonValue, out: &mut MetaSlots) {
    if !matches!(obj, JsonValue::Object(_)) {
        return;
    }
    // Skip non-article graph nodes (BreadcrumbList, WebSite, Organization) when grabbing headline
    if let Some(ty) = obj.get("@type").and_then(|v| v.as_str())
        && matches!(
            ty,
            "BreadcrumbList" | "WebSite" | "Organization" | "Person" | "ImageObject" | "SearchAction"
        ) {
            return;
        }
    if let Some(s) = obj
        .get("headline")
        .or_else(|| obj.get("name"))
        .and_then(|v| v.as_str())
    {
        MetaSlots::set_slot_jsonld(&mut out.title, 0, s);
    }
    if let Some(s) = obj.get("description").and_then(|v| v.as_str()) {
        MetaSlots::set_slot_jsonld(&mut out.excerpt, 0, s);
    }
    if let Some(s) = obj.get("datePublished").and_then(|v| v.as_str()) {
        MetaSlots::set_slot_jsonld(&mut out.published_time, 0, s);
    }
    if let Some(author) = obj.get("author") {
        let name = author
            .as_str()
            .or_else(|| author.get("name").and_then(|v| v.as_str()))
            .or_else(|| match author {
                JsonValue::Array(arr) => arr.first().and_then(|a| {
                    a.as_str()
                        .or_else(|| a.get("name").and_then(|v| v.as_str()))
                }),
                _ => None,
            });
        if let Some(n) = name {
            MetaSlots::set_slot_jsonld(&mut out.byline, 0, n);
        }
    }
    if let Some(pub_name) = obj
        .get("publisher")
        .and_then(|p| p.get("name"))
        .and_then(|v| v.as_str())
    {
        MetaSlots::set_slot_jsonld(&mut out.site_name, 1, pub_name);
    }
}

fn get_article_title(doc: &Document) -> String {
    let orig_title = doc
        .head
        .and_then(|h| doc.find_first_tag(h, "title"))
        .or_else(|| doc.find_first_tag(doc.root, "title"))
        .map(|t| doc.normalized_text(t))
        .unwrap_or_default();
    let h1_title = doc
        .find_first_tag(doc.root, "h1")
        .map(|h| doc.normalized_text(h))
        .unwrap_or_default();

    let mut cur_title = orig_title;
    let separators = [" | ", " - ", " — ", " – ", " :: ", " » ", " / ", " \\ "];

    if separators.iter().any(|sep| cur_title.contains(sep)) {
        for sep in separators {
            if let Some(idx) = cur_title.rfind(sep) {
                let prefix = cur_title[..idx].trim();
                let suffix = cur_title[idx + sep.len()..].trim();
                if !h1_title.is_empty()
                    && (prefix.eq_ignore_ascii_case(&h1_title)
                        || suffix.eq_ignore_ascii_case(&h1_title))
                {
                    cur_title = h1_title.clone();
                } else if prefix.split_whitespace().count() >= 3 {
                    cur_title = prefix.to_string();
                } else if suffix.split_whitespace().count() >= 3 {
                    cur_title = suffix.to_string();
                }
                break;
            }
        }
    }

    if cur_title.is_empty() && !h1_title.is_empty() {
        cur_title = h1_title;
    }

    collapse_whitespace(&cur_title)
}

fn prep_document(doc: &mut Document) {
    let mut brs = Vec::new();
    let collect_brs = doc.has_br;
    let mut cur = doc.nodes[doc.root].first_child();
    while let Some(id) = cur {
        if !doc.is_live(id) {
            cur = doc.next_after_subtree(id, doc.root);
            continue;
        }
        if let NodeKind::Element(e) = doc.nodes[id].kind {
            match e.tag {
                Atom::SCRIPT | Atom::STYLE | Atom::NOSCRIPT => {
                    let next = doc.next_after_subtree(id, doc.root);
                    doc.decompose(id);
                    cur = next;
                    continue;
                }
                Atom::FONT => doc.rename_atom(id, Atom::SPAN),
                Atom::BR if collect_brs => brs.push(id),
                _ => {}
            }
            cur = doc.next_in_subtree(id, doc.root, true);
        } else {
            cur = doc.next_after_subtree(id, doc.root);
        }
    }
    if !brs.is_empty() {
        replace_brs(doc, brs);
    }
}

fn is_whitespace_text(doc: &Document, id: NodeId) -> bool {
    doc.text_data(id).map(|s| s.trim().is_empty()).unwrap_or(false)
}

fn is_phrasing_content(doc: &Document, id: NodeId) -> bool {
    match doc.nodes[id].kind {
        NodeKind::Text(_) => true,
        NodeKind::Element(e) => matches!(
            doc.atom_str(e.tag),
            "abbr"
                | "audio"
                | "b"
                | "bdo"
                | "br"
                | "button"
                | "cite"
                | "code"
                | "data"
                | "datalist"
                | "dfn"
                | "em"
                | "embed"
                | "i"
                | "img"
                | "input"
                | "kbd"
                | "label"
                | "mark"
                | "math"
                | "meter"
                | "noscript"
                | "object"
                | "output"
                | "progress"
                | "q"
                | "ruby"
                | "samp"
                | "script"
                | "select"
                | "small"
                | "span"
                | "strong"
                | "sub"
                | "sup"
                | "textarea"
                | "time"
                | "var"
                | "wbr"
                | "a"
                | "del"
                | "ins"
        ),
        _ => false,
    }
}

/// Replace `<br><br>` sequences with `<p>` elements (Mozilla Readability `_replaceBrs`).
fn replace_brs(doc: &mut Document, brs: Vec<NodeId>) {
    for br in brs {
        if !doc.is_live(br) {
            continue;
        }
        let mut next = doc.nodes[br].next_sibling();
        let mut extra_brs = Vec::new();
        while let Some(n) = next {
            if is_whitespace_text(doc, n) {
                next = doc.nodes[n].next_sibling();
            } else if doc.tag(n) == Some("br") {
                extra_brs.push(n);
                next = doc.nodes[n].next_sibling();
            } else {
                break;
            }
        }
        if extra_brs.is_empty() {
            continue;
        }
        for ebr in extra_brs {
            doc.decompose(ebr);
        }
        doc.rename(br, "p");
        let mut cur = doc.nodes[br].next_sibling();
        while let Some(c) = cur {
            let following = doc.nodes[c].next_sibling();
            if doc.tag(c) == Some("br") {
                let mut probe = following;
                let mut is_double = false;
                while let Some(pn) = probe {
                    if is_whitespace_text(doc, pn) {
                        probe = doc.nodes[pn].next_sibling();
                    } else {
                        is_double = doc.tag(pn) == Some("br");
                        break;
                    }
                }
                if is_double {
                    break;
                }
            }
            if !is_phrasing_content(doc, c) {
                break;
            }
            doc.append_child(br, c);
            cur = following;
        }
    }
}

#[inline]
fn is_probably_visible(doc: &Document, id: NodeId) -> bool {
    let NodeKind::Element(e) = doc.nodes[id].kind else {
        return true;
    };
    let mut cur = e.first_attr;
    while cur != NO_ATTR {
        let entry = doc.attrs[cur as usize];
        match entry.key {
            Atom::HIDDEN => return false,
            Atom::ARIA_HIDDEN if doc.span_str(entry.val) == "true" => return false,
            Atom::STYLE => {
                let s = doc.span_str(entry.val);
                if style_has_decl(s, "display:none") || style_has_decl(s, "visibility:hidden") {
                    return false;
                }
            }
            _ => {}
        }
        cur = entry.next;
    }
    true
}

fn class_weight(doc: &Document, id: NodeId, flags: u8) -> f64 {
    if flags & FLAG_WEIGHT_CLASSES == 0 {
        return 0.0;
    }
    let NodeKind::Element(e) = doc.nodes[id].kind else {
        return 0.0;
    };
    if e.first_attr == NO_ATTR {
        return 0.0;
    }
    let mut weight = 0.0;
    let mut seen_cls = false;
    let mut seen_id = false;
    let mut cur = e.first_attr;
    while cur != NO_ATTR {
        let entry = doc.attrs[cur as usize];
        if entry.key == Atom::CLASS && !seen_cls {
            seen_cls = true;
            let cls = doc.span_str(entry.val);
            if !cls.is_empty() {
                with_lower_bytes(cls, |b| {
                    if bytes_is_negative(b) {
                        weight -= 25.0;
                    }
                    if bytes_is_positive(b) {
                        weight += 25.0;
                    }
                });
            }
        } else if entry.key == Atom::ID && !seen_id {
            seen_id = true;
            let id_attr = doc.span_str(entry.val);
            if !id_attr.is_empty() {
                with_lower_bytes(id_attr, |b| {
                    if bytes_is_negative(b) {
                        weight -= 25.0;
                    }
                    if bytes_is_positive(b) {
                        weight += 25.0;
                    }
                });
            }
        }
        cur = entry.next;
    }
    weight
}

fn init_node_score(doc: &Document, id: NodeId, flags: u8) -> f64 {
    let base = match doc.tag_atom(id) {
        Some(Atom::DIV) => 5.0,
        Some(Atom::PRE | Atom::TD | Atom::BLOCKQUOTE) => 3.0,
        Some(
            Atom::ADDRESS
            | Atom::OL
            | Atom::UL
            | Atom::DL
            | Atom::DD
            | Atom::DT
            | Atom::LI
            | Atom::FORM,
        ) => -3.0,
        Some(
            Atom::H1 | Atom::H2 | Atom::H3 | Atom::H4 | Atom::H5 | Atom::H6 | Atom::TH,
        ) => -5.0,
        _ => 0.0,
    };
    base + class_weight(doc, id, flags)
}

/// Single-pass fused Readability scorer: prunes scripts/invisible/unlikely/empty nodes,
/// promotes leaf `<div>`s to `<p>`, scores paragraphs into ancestors, and scales every
/// candidate by `(1 - link_density)` on post-order exit — all in ONE O(N) DOM traversal.
fn grab_article(doc: &mut Document, flags: u8) -> Option<NodeId> {
    struct GrabFrame {
        node: NodeId,
        enter_total: usize,
        enter_commas: usize,
        enter_link: f64,
        enter_started: bool,
        entered_inside_a: bool,
        is_empty_check_tag: bool,
        is_score_tag: bool,
        is_div: bool,
        has_media: bool,
        has_block_desc: bool,
        a_pushed: bool,
        prev_a_weight: f64,
    }

    let body = doc.find_html_body().unwrap_or(doc.root);
    let strip_unlikely = (flags & FLAG_STRIP_UNLIKELYS) != 0;

    let n_nodes = doc.nodes.len();
    let mut scores = vec![f64::NAN; n_nodes];
    let mut top_candidate: Option<NodeId> = None;
    let mut top_score = f64::NEG_INFINITY;
    let mut ld_fallback: Vec<NodeId> = Vec::new();
    let mut stack: Vec<GrabFrame> = Vec::with_capacity(32);

    let mut total_chars = 0usize;
    let mut commas = 0usize;
    let mut link_chars = 0.0f64;
    let mut in_ws = false;
    let mut started = false;
    let mut a_weight = 0.0f64;

    let mut cur = doc.nodes[body].first_child();
    while let Some(node) = cur {
        let mut descended = false;
        let mut p_next_sib = doc.nodes[node].next_sibling();
        let mut p_parent = doc.nodes[node].parent();

        if doc.is_live(node) {
            match doc.nodes[node].kind {
                NodeKind::Text(span) => {
                    let s = doc.span_str(span);
                    if a_weight > 0.0 {
                        let local = count_text_stats_and_local(
                            s,
                            &mut total_chars,
                            &mut commas,
                            &mut in_ws,
                            &mut started,
                        );
                        link_chars += local as f64 * a_weight;
                    } else {
                        count_text_stats(
                            s,
                            &mut total_chars,
                            &mut commas,
                            &mut in_ws,
                            &mut started,
                        );
                    }
                }
                NodeKind::Comment(_) | NodeKind::Document => {}
                NodeKind::Element(e) => {
                    let mut tag = e.tag;
                    if matches!(tag, Atom::SCRIPT | Atom::STYLE | Atom::NOSCRIPT) {
                        doc.decompose(node);
                    } else {
                        if tag == Atom::FONT {
                            doc.rename_atom(node, Atom::SPAN);
                            tag = Atom::SPAN;
                        }

                        if let Some(par) = stack.last_mut() {
                            if matches!(
                                tag,
                                Atom::IMG
                                    | Atom::PICTURE
                                    | Atom::VIDEO
                                    | Atom::AUDIO
                                    | Atom::PRE
                            ) {
                                par.has_media = true;
                            }
                            if matches!(
                                tag,
                                Atom::BLOCKQUOTE
                                    | Atom::DL
                                    | Atom::DIV
                                    | Atom::IMG
                                    | Atom::OL
                                    | Atom::P
                                    | Atom::PRE
                                    | Atom::TABLE
                                    | Atom::UL
                                    | Atom::SELECT
                            ) {
                                par.has_block_desc = true;
                            }
                        }

                        let is_body_or_a_or_html = matches!(tag, Atom::BODY | Atom::A | Atom::HTML);
                        if e.first_attr != NO_ATTR
                            && grab_attrs_drop(
                                doc,
                                e.first_attr,
                                strip_unlikely && !is_body_or_a_or_html,
                            )
                        {
                            doc.decompose(node);
                        } else {
                            let is_empty_check_tag = matches!(
                                tag,
                                Atom::DIV
                                    | Atom::SECTION
                                    | Atom::HEADER
                                    | Atom::H1
                                    | Atom::H2
                                    | Atom::H3
                                    | Atom::H4
                                    | Atom::H5
                                    | Atom::H6
                            );
                            let is_score_tag = matches!(
                                tag,
                                Atom::SECTION
                                    | Atom::H2
                                    | Atom::H3
                                    | Atom::H4
                                    | Atom::H5
                                    | Atom::H6
                                    | Atom::P
                                    | Atom::TD
                                    | Atom::PRE
                            );
                            let is_div = tag == Atom::DIV;

                            if let Some(ch) = doc.nodes[node].first_child() {
                                let (a_pushed, prev_a_weight) = if tag == Atom::A {
                                    let href =
                                        doc.attr_atom(node, Atom::HREF).unwrap_or("").trim();
                                    let coeff = if href.is_empty() || href.starts_with('#') {
                                        0.3
                                    } else {
                                        1.0
                                    };
                                    let prev = a_weight;
                                    a_weight = a_weight.max(coeff);
                                    (true, prev)
                                } else {
                                    (false, a_weight)
                                };
                                stack.push(GrabFrame {
                                    node,
                                    enter_total: total_chars,
                                    enter_commas: commas,
                                    enter_link: link_chars,
                                    enter_started: started,
                                    entered_inside_a: prev_a_weight > 0.0,
                                    is_empty_check_tag,
                                    is_score_tag,
                                    is_div,
                                    has_media: false,
                                    has_block_desc: false,
                                    a_pushed,
                                    prev_a_weight,
                                });
                                cur = Some(ch);
                                descended = true;
                            } else if is_empty_check_tag {
                                doc.decompose(node);
                            }
                        }
                    }
                }
            }
        }

        if descended {
            continue;
        }

        let mut next = None;
        let mut p = node;
        while p != body {
            if let Some(sib) = p_next_sib {
                next = Some(sib);
                break;
            }
            let Some(par) = p_parent else {
                break;
            };
            p_next_sib = doc.nodes[par].next_sibling();
            p_parent = doc.nodes[par].parent();

            if let Some(frame) = stack.pop_if(|f| f.node == par) {
                if frame.a_pushed {
                    a_weight = frame.prev_a_weight;
                }
                if let Some(gp) = stack.last_mut() {
                    gp.has_media |= frame.has_media;
                    gp.has_block_desc |= frame.has_block_desc;
                }
                let delta = total_chars - frame.enter_total;
                let c_total = if frame.enter_started && delta > 0 {
                    delta - 1
                } else {
                    delta
                };
                let c_commas = commas - frame.enter_commas;

                if frame.is_empty_check_tag && c_total == 0 && !frame.has_media {
                    doc.decompose(par);
                } else {
                    let mut score_this = frame.is_score_tag;
                    if frame.is_div && !frame.has_block_desc {
                        doc.rename_atom(par, Atom::P);
                        score_this = true;
                    }
                    if score_this && c_total >= 25 {
                        let content_score =
                            1.0 + c_commas as f64 + ((c_total / 100).min(3)) as f64;
                        let mut ancestor = p_parent;
                        let mut level = 0usize;
                        while let Some(anc) = ancestor {
                            if level >= 5 || !doc.is_element(anc) {
                                break;
                            }
                            if scores[anc].is_nan() {
                                scores[anc] = init_node_score(doc, anc, flags);
                            }
                            let divider = match level {
                                0 => 1.0,
                                1 => 2.0,
                                _ => (level * 3) as f64,
                            };
                            scores[anc] += content_score / divider;
                            ancestor = doc.nodes[anc].parent();
                            level += 1;
                        }
                    }

                    if !scores[par].is_nan() {
                        if frame.entered_inside_a {
                            ld_fallback.push(par);
                        } else {
                            let c_link = link_chars - frame.enter_link;
                            let ld = if c_total == 0 {
                                0.0
                            } else {
                                (c_link / c_total as f64).min(1.0)
                            };
                            let scaled = scores[par] * (1.0 - ld);
                            scores[par] = scaled;
                            if scaled > top_score {
                                top_score = scaled;
                                top_candidate = Some(par);
                            }
                        }
                    }
                }
            }
            p = par;
        }
        cur = next;
    }

    if !scores[body].is_nan() {
        let ld = if total_chars == 0 {
            0.0
        } else {
            (link_chars / total_chars as f64).min(1.0)
        };
        let scaled = scores[body] * (1.0 - ld);
        scores[body] = scaled;
        if scaled > top_score {
            top_score = scaled;
            top_candidate = Some(body);
        }
    }
    if let Some(html_id) = doc.nodes[body].parent()
        && html_id < n_nodes
        && !scores[html_id].is_nan()
        && scores[html_id] > top_score
    {
        let ld = doc.link_density(html_id);
        let scaled = scores[html_id] * (1.0 - ld);
        scores[html_id] = scaled;
        if scaled > top_score {
            top_score = scaled;
            top_candidate = Some(html_id);
        }
    }
    for cand in ld_fallback {
        if doc.is_live(cand) && !scores[cand].is_nan() {
            let ld = doc.link_density(cand);
            let scaled = scores[cand] * (1.0 - ld);
            scores[cand] = scaled;
            if scaled > top_score {
                top_score = scaled;
                top_candidate = Some(cand);
            }
        }
    }

    let mut top = match top_candidate {
        Some(c) if doc.tag_atom(c) != Some(Atom::HTML) => c,
        _ => {
            if total_chars == 0 {
                return None;
            }
            body
        }
    };

    if top != body {
        let mut parent_opt = doc.nodes[top].parent();
        while let Some(par) = parent_opt {
            if par == body || doc.tag_atom(par) == Some(Atom::HTML) || !doc.is_element(par) {
                break;
            }
            if !scores[par].is_nan() && scores[par] > top_score * 0.75 {
                top = par;
                top_score = scores[par];
                break;
            }
            parent_opt = doc.nodes[par].parent();
        }
        let mut anc_opt = doc.nodes[top].parent();
        let mut hops = 0usize;
        while let Some(anc) = anc_opt {
            hops += 1;
            if hops > 4
                || anc == body
                || doc.tag_atom(anc) == Some(Atom::HTML)
                || !doc.is_element(anc)
            {
                break;
            }
            if !scores[anc].is_nan() && scores[anc] > 0.0 {
                let mut strong_children = 0usize;
                let mut ch = doc.nodes[anc].first_child();
                while let Some(c) = ch {
                    if doc.is_live(c)
                        && !scores[c].is_nan()
                        && scores[c] >= (top_score * 0.25).max(15.0)
                    {
                        strong_children += 1;
                    }
                    ch = doc.nodes[c].next_sibling();
                }
                if strong_children >= 2 && doc.link_density(anc) < 0.25 {
                    top = anc;
                    top_score = scores[anc].max(top_score);
                    break;
                }
            }
            anc_opt = doc.nodes[anc].parent();
        }
    }

    let page_div = doc.alloc_element(
        "div",
        &[("id", "readability-page-1"), ("class", "page")],
    );

    if top == body {
        let mut ch = doc.nodes[body].first_child();
        while let Some(c) = ch {
            let next = doc.nodes[c].next_sibling();
            if doc.is_live(c) {
                doc.append_child(page_div, c);
            }
            ch = next;
        }
        return Some(page_div);
    }

    let sibling_threshold = (top_score * 0.2).max(10.0);
    let top_class_raw = doc.attr(top, "class").unwrap_or("").trim();
    let top_class = if top_class_raw.is_empty() {
        String::new()
    } else {
        top_class_raw.to_string()
    };

    if let Some(parent_of_top) = doc.nodes[top].parent() {
        let mut sib_opt = doc.nodes[parent_of_top].first_child();
        while let Some(sib) = sib_opt {
            let next = doc.nodes[sib].next_sibling();
            if !doc.is_live(sib) {
                sib_opt = next;
                continue;
            }
            let mut append = sib == top;
            if !append && doc.is_element(sib) {
                let mut bonus = 0.0;
                if !top_class.is_empty()
                    && doc.attr(sib, "class").unwrap_or("").trim() == top_class
                {
                    bonus = top_score * 0.2;
                }
                if sib < n_nodes && !scores[sib].is_nan() && scores[sib] + bonus >= sibling_threshold
                {
                    append = true;
                }
                if !append && doc.tag(sib) == Some("p") {
                    let ld = doc.link_density(sib);
                    let content = doc.normalized_text(sib);
                    let len = content.chars().count();
                    if (len > 80 && ld < 0.25)
                        || (len > 0 && len <= 80 && ld == 0.0 && content.ends_with('.'))
                    {
                        append = true;
                    }
                }
            }
            if append {
                if matches!(doc.tag(sib), Some("article" | "main" | "section")) {
                    doc.rename(sib, "div");
                }
                doc.append_child(page_div, sib);
            }
            sib_opt = next;
        }
    } else {
        doc.append_child(page_div, top);
    }

    Some(page_div)
}

fn prep_article(
    doc: &mut Document,
    article: NodeId,
    meta: &Metadata,
    flags: u8,
    base_url: &str,
    keep_classes: bool,
) -> usize {
    let mut cond_tables = Vec::new();
    let mut cond_uls = Vec::new();
    let mut cond_divs = Vec::new();
    let do_cond = (flags & FLAG_CLEAN_CONDITIONALLY) != 0;
    let mut article_text_len: Option<usize> = None;

    let mut cur = doc.nodes[article].first_child();
    while let Some(id) = cur {
        if !doc.is_live(id) {
            cur = doc.next_after_subtree(id, article);
            continue;
        }
        if let NodeKind::Element(e) = doc.nodes[id].kind {
            let tag = e.tag;
            let drop_node = match tag {
                Atom::FORM
                | Atom::FIELDSET
                | Atom::OBJECT
                | Atom::EMBED
                | Atom::FOOTER
                | Atom::LINK
                | Atom::INPUT
                | Atom::TEXTAREA
                | Atom::SELECT
                | Atom::BUTTON
                | Atom::NAV
                | Atom::AUDIO
                | Atom::VIDEO => true,
                Atom::ASIDE => {
                    let total = *article_text_len.get_or_insert_with(|| doc.normalized_text_len(article));
                    let sub = doc.normalized_text_len(id);
                    !(sub >= 150 && sub * 2 >= total && doc.link_density(id) < 0.4)
                }
                Atom::IFRAME => !is_video_embed_src(doc.attr_atom(id, Atom::SRC).unwrap_or("")),
                Atom::H1 | Atom::H2 if !meta.title.is_empty() => {
                    let h_text = doc.normalized_text(id);
                    heading_duplicates_title(&h_text, &meta.title)
                }
                _ => false,
            } || (e.first_attr != NO_ATTR
                && node_is_share_attrs(doc, e.first_attr)
                && doc.normalized_text_len(id) < 500);

            if drop_node {
                let next = doc.next_after_subtree(id, article);
                doc.decompose(id);
                cur = next;
                continue;
            }

            if do_cond {
                match tag {
                    Atom::TABLE => cond_tables.push(id),
                    Atom::UL => cond_uls.push(id),
                    Atom::DIV => cond_divs.push(id),
                    _ => {}
                }
            }
            cur = doc.next_in_subtree(id, article, true);
        } else {
            cur = doc.next_after_subtree(id, article);
        }
    }

    if do_cond {
        cond_tables.reverse();
        cond_uls.reverse();
        cond_divs.reverse();
        for node in cond_tables {
            clean_one_conditionally(doc, node, "table", flags);
        }
        for node in cond_uls {
            clean_one_conditionally(doc, node, "ul", flags);
        }
        for node in cond_divs {
            clean_one_conditionally(doc, node, "div", flags);
        }
    }

    let resolve_urls = !base_url.is_empty();
    let mut text_len = 0usize;
    let mut in_ws = false;
    let mut started = false;
    let mut cur = doc.nodes[article].first_child();
    while let Some(id) = cur {
        if !doc.is_live(id) {
            cur = doc.next_after_subtree(id, article);
            continue;
        }
        match doc.nodes[id].kind {
            NodeKind::Text(span) => {
                count_text_len_only(doc.span_str(span), &mut text_len, &mut in_ws, &mut started);
                cur = doc.next_after_subtree(id, article);
            }
            NodeKind::Element(e) => {
                let drop_node = match e.tag {
                    Atom::P => {
                        !doc.has_non_whitespace_text(id) && !doc.has_descendant_atom(id, MEDIA_ATOMS)
                    }
                    Atom::H1 | Atom::H2 | Atom::H3 | Atom::H4 | Atom::H5 | Atom::H6 => {
                        e.first_attr != NO_ATTR && class_weight(doc, id, flags) < 0.0
                    }
                    _ => false,
                };
                if drop_node {
                    let next = doc.next_after_subtree(id, article);
                    doc.decompose(id);
                    cur = next;
                    continue;
                }

                if e.first_attr != NO_ATTR {
                    let mut new_first = NO_ATTR;
                    let mut new_last = NO_ATTR;
                    let mut acur = e.first_attr;
                    let mut resolved_href = false;
                    let mut resolved_src = false;
                    while acur != NO_ATTR {
                        let entry = doc.attrs[acur as usize];
                        let next_a = entry.next;
                        let key = entry.key;
                        let keep = matches!(
                            key,
                            Atom::HREF
                                | Atom::SRC
                                | Atom::SRCSET
                                | Atom::DATA_SRC
                                | Atom::DATA_ORIGINAL
                                | Atom::DATA_LAZY_SRC
                                | Atom::DATA_LANGUAGE
                                | Atom::DATA_LANG
                                | Atom::DATA_CODE_LANG
                                | Atom::DATA_CALLOUT
                                | Atom::DATA_WARKDOWN_MATH
                                | Atom::DATA_WARKDOWN_LANG
                                | Atom::DATA_WARKDOWN_CALLOUT
                                | Atom::ALT
                                | Atom::TITLE
                                | Atom::COLSPAN
                                | Atom::ROWSPAN
                                | Atom::START
                                | Atom::WIDTH
                                | Atom::HEIGHT
                        ) || (keep_classes && key == Atom::CLASS);
                        if keep {
                            if resolve_urls {
                                if key == Atom::HREF && !resolved_href {
                                    resolved_href = true;
                                    let t = doc.span_str(entry.val).trim();
                                    if !t.is_empty()
                                        && !t.starts_with('#')
                                        && !url::has_unsafe_scheme(t)
                                        && (!url::is_http_url(t) || t.contains("/."))
                                    {
                                        doc.resolve_attr_entry_url(acur, base_url);
                                    }
                                } else if key == Atom::SRC && !resolved_src {
                                    resolved_src = true;
                                    let t = doc.span_str(entry.val).trim();
                                    if !t.is_empty()
                                        && !url::is_data_url(t)
                                        && (!url::is_http_url(t) || t.contains("/."))
                                    {
                                        doc.resolve_attr_entry_url(acur, base_url);
                                    }
                                }
                            }
                            doc.attrs[acur as usize].next = NO_ATTR;
                            if new_first == NO_ATTR {
                                new_first = acur;
                            } else {
                                doc.attrs[new_last as usize].next = acur;
                            }
                            new_last = acur;
                        }
                        acur = next_a;
                    }
                    if let NodeKind::Element(el) = &mut doc.nodes[id].kind {
                        el.first_attr = new_first;
                        el.last_attr = new_last;
                    }
                }
                cur = doc.next_in_subtree(id, article, true);
            }
            NodeKind::Document => {
                cur = doc.next_in_subtree(id, article, true);
            }
            NodeKind::Comment(_) => {
                cur = doc.next_after_subtree(id, article);
            }
        }
    }
    text_len
}

fn normalize_title_cmp(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.trim().chars() {
        match ch {
            '\u{2018}' | '\u{2019}' | '\u{2032}' => out.push('\''),
            '\u{201C}' | '\u{201D}' => out.push('"'),
            '\u{00A0}' => out.push(' '),
            c => out.push(c.to_ascii_lowercase()),
        }
    }
    out
}

pub(crate) fn heading_duplicates_title(heading: &str, title: &str) -> bool {
    if heading.is_empty() || title.is_empty() {
        return false;
    }
    let h_norm = normalize_title_cmp(heading);
    let h_no_prefix = h_norm
        .strip_prefix("title:")
        .map(str::trim)
        .unwrap_or(&h_norm);
    let h_clean = h_no_prefix
        .strip_suffix(" open access")
        .map(|s| s.trim_end_matches(|c: char| c.is_whitespace() || c == '—' || c == '–' || c == '-'))
        .unwrap_or(h_no_prefix);
    let t_norm = normalize_title_cmp(title);
    if h_norm == t_norm || h_no_prefix == t_norm || h_clean == t_norm {
        return true;
    }
    for sep in [
        " | ", " - ", " — ", " – ", " :: ", " » ", " · ", " • ", " ◆ ", " : ", " / ", "—", "–",
    ] {
        for idx in [t_norm.find(sep), t_norm.rfind(sep)].into_iter().flatten() {
            let prefix = t_norm[..idx].trim();
            let suffix = t_norm[idx + sep.len()..].trim();
            if h_norm == prefix
                || h_norm == suffix
                || h_no_prefix == prefix
                || h_no_prefix == suffix
                || h_clean == prefix
                || h_clean == suffix
            {
                return true;
            }
        }
    }
    false
}

fn is_data_table(doc: &Document, table: NodeId) -> bool {
    if doc.attr(table, "role") == Some("presentation") {
        return false;
    }
    if doc.has_descendant_tag(table, &["th", "caption"]) {
        return true;
    }
    let mut row_count = 0usize;
    let mut multi_col = false;
    let mut cur = doc.nodes[table].first_child();
    while let Some(id) = cur {
        if !doc.is_live(id) {
            cur = doc.next_after_subtree(id, table);
            continue;
        }
        match doc.tag(id) {
            Some("table") => {
                cur = doc.next_after_subtree(id, table);
                continue;
            }
            Some("tr") => {
                row_count += 1;
                if !multi_col {
                    let mut cells = 0usize;
                    let mut c = doc.nodes[id].first_child();
                    while let Some(cell) = c {
                        if doc.is_live(cell) && matches!(doc.tag(cell), Some("td" | "th")) {
                            cells += 1;
                            if cells >= 2 {
                                multi_col = true;
                                break;
                            }
                        }
                        c = doc.nodes[cell].next_sibling();
                    }
                }
                if row_count >= 2 && multi_col {
                    return true;
                }
                cur = doc.next_after_subtree(id, table);
                continue;
            }
            Some("thead" | "tbody" | "tfoot") => {
                cur = doc.next_in_subtree(id, table, true);
                continue;
            }
            _ => {
                cur = doc.next_after_subtree(id, table);
                continue;
            }
        }
    }
    false
}

/// Fused single-pass O(1)-space conditional cleaner: computes descendant counts, `pre`/`code`
/// preservation, collapsed text length, comma count, and link density in ONE subtree walk.
fn clean_one_conditionally(doc: &mut Document, node: NodeId, tag: &str, flags: u8) {
    if !doc.is_live(node) {
        return;
    }
    if tag == "table" && is_data_table(doc, node) {
        return;
    }

    let weight = class_weight(doc, node, flags);
    if weight < 0.0 {
        doc.decompose(node);
        return;
    }
    let mut p_count = 0usize;
    let mut img_count = 0usize;
    let mut li_count_raw = 0usize;
    let mut input_count = 0usize;
    let mut has_heading = false;

    let mut total_chars = 0usize;
    let mut commas = 0usize;
    let mut link_chars = 0.0f64;
    let mut in_ws = false;
    let mut started = false;
    let mut a_weight = 0.0f64;
    let mut a_stack: SmallStack<(NodeId, f64), 8> = SmallStack::new((0, 0.0));

    let mut cur = doc.nodes[node].first_child();
    while let Some(id) = cur {
        let mut descended = false;
        if doc.is_live(id) {
            match doc.nodes[id].kind {
                NodeKind::Text(span) => {
                    let s = doc.span_str(span);
                    if a_weight > 0.0 {
                        let local = count_text_stats_and_local(
                            s,
                            &mut total_chars,
                            &mut commas,
                            &mut in_ws,
                            &mut started,
                        );
                        link_chars += local as f64 * a_weight;
                    } else {
                        count_text_stats(
                            s,
                            &mut total_chars,
                            &mut commas,
                            &mut in_ws,
                            &mut started,
                        );
                    }
                    if commas >= 10 {
                        return;
                    }
                }
                NodeKind::Element(e) => {
                    match e.tag {
                        Atom::PRE
                        | Atom::CODE
                        | Atom::MATH
                        | Atom::MJX_CONTAINER
                        | Atom::WARKDOWN_MATH => return,
                        Atom::P => p_count += 1,
                        Atom::IMG => img_count += 1,
                        Atom::LI => li_count_raw += 1,
                        Atom::INPUT => input_count += 1,
                        Atom::H1 | Atom::H2 | Atom::H3 | Atom::H4 | Atom::H5 | Atom::H6 => {
                            has_heading = true;
                        }
                        _ => {}
                    }
                    if let Some(ch) = doc.nodes[id].first_child() {
                        if e.tag == Atom::A {
                            let href = doc.attr_atom(id, Atom::HREF).unwrap_or("").trim();
                            let coeff = if href.is_empty() || href.starts_with('#') {
                                0.3
                            } else {
                                1.0
                            };
                            a_stack.push((id, a_weight));
                            a_weight = a_weight.max(coeff);
                        }
                        cur = Some(ch);
                        descended = true;
                    }
                }
                NodeKind::Document => {
                    if let Some(ch) = doc.nodes[id].first_child() {
                        cur = Some(ch);
                        descended = true;
                    }
                }
                NodeKind::Comment(_) => {}
            }
        }
        if descended {
            continue;
        }
        let mut next = None;
        let mut p = id;
        while p != node {
            if let Some(sib) = doc.nodes[p].next_sibling() {
                next = Some(sib);
                break;
            }
            match doc.nodes[p].parent() {
                Some(par) => {
                    if let Some(&(aid, prev_w)) = a_stack.last()
                        && par == aid {
                            a_stack.pop();
                            a_weight = prev_w;
                        }
                    p = par;
                }
                None => break,
            }
        }
        cur = next;
    }

    if commas >= 10 {
        return;
    }

    let li_count = li_count_raw as isize - 100;
    let ld = if total_chars == 0 {
        0.0
    } else {
        (link_chars / total_chars as f64).min(1.0)
    };

    let is_list = tag == "ul" || tag == "ol";
    // Preserve prose/diagram containers with bullet items or substantial text, and pure photo galleries
    // (0 text + >=2 images), while still dropping link-heavy ad/recirc divs.
    let img_heavy_drop = !is_list
        && img_count > 1
        && (p_count as f64 / img_count as f64) < 0.5
        && total_chars > 0
        && total_chars < 120
        && li_count_raw == 0;
    let tiny_non_list_drop = !is_list
        && img_count == 0
        && (total_chars == 0
            || (total_chars < 25 && !has_heading && (weight < 0.0 || ld > 0.2 || input_count > 0)));
    // Inside an already-selected article, preserve documentation/bibliography/See-Also <ul> lists
    // (navigation chrome is already stripped by nav/aside/role/unlikely rules); only drop lists if
    // dominated by inputs (already checked) or negative class weight (already dropped above).
    let link_dense_drop = if is_list {
        false
    } else {
        (weight < 25.0 && ld > 0.2) || (weight >= 25.0 && ld > 0.5)
    };

    let should_remove = img_heavy_drop
        || (!is_list && li_count > p_count as isize)
        || (input_count * 3 > p_count)
        || tiny_non_list_drop
        || link_dense_drop;

    if should_remove {
        doc.decompose(node);
    }
}
