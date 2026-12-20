//! 2025-2026 DOM standardization passes inspired by Defuddle, Trafilatura, and modern
//! agentic Markdown pipelines (zero external dependencies):
//! - KaTeX & MathJax LaTeX recovery (`$...$` / `$$...$$`)
//! - Lazy-loaded & `<picture>` / `srcset` image resolution
//! - Code-block line-number gutter, copy-button, and `data-language` normalization
//! - Heading permalink anchor (`#`, `¶`, `🔗`) stripping
//! - GitHub / Obsidian / Docusaurus / MkDocs callout/admonition standardization
//! - Safe partial-selector removal for modern cookie/newsletter/promo overlays

use crate::dom::{ascii_contains_ignore_case, collapse_whitespace, Atom, Document, NodeId, NodeKind, NO_ATTR};
use crate::url;

pub(crate) const HEADING_ATOMS: &[Atom] = &[Atom::H1, Atom::H2, Atom::H3, Atom::H4, Atom::H5, Atom::H6];
pub(crate) const MAIN_ARTICLE_ATOMS: &[Atom] = &[Atom::MAIN, Atom::ARTICLE];
const CODE_CONTEXT_ATOMS: &[Atom] = &[Atom::PRE, Atom::CODE, Atom::TABLE, Atom::FIGURE];

#[inline]
fn bytes_matches_clutter_partial(b: &[u8]) -> bool {
    let mut i = 0;
    while i < b.len() {
        let rem = &b[i..];
        let matched = match b[i] {
            b'a' => {
                rem.starts_with(b"announcement-bar")
                    || rem.starts_with(b"author-bio")
                    || rem.starts_with(b"akismet")
                    || rem.starts_with(b"articlecomments")
                    || rem.starts_with(b"article-body__footer")
                    || rem.starts_with(b"access-wall")
            }
            b'c' => {
                rem.starts_with(b"cookie-banner")
                    || rem.starts_with(b"cookie-consent")
                    || rem.starts_with(b"cookie-notice")
                    || rem.starts_with(b"cookie-modal")
                    || rem.starts_with(b"cookie-notification")
                    || rem.starts_with(b"cc-window")
                    || rem.starts_with(b"comment-respond")
                    || rem.starts_with(b"comment-list")
                    || rem.starts_with(b"commentlist")
                    || rem.starts_with(b"comment-widget")
                    || rem.starts_with(b"comments-list")
                    || rem.starts_with(b"comment-thread")
                    || rem.starts_with(b"comments-area")
                    || rem.starts_with(b"comments-body")
                    || rem.starts_with(b"comments-head")
                    || rem.starts_with(b"comments-nest")
                    || rem.starts_with(b"contributor-bio")
                    || rem.starts_with(b"contributors-wrapper")
            }
            b'e' => rem.starts_with(b"email-capture") || rem.starts_with(b"extra-services"),
            b'f' => rem.starts_with(b"floating-cta"),
            b'g' => rem.starts_with(b"gdpr-banner") || rem.starts_with(b"gdpr-consent"),
            b'j' => {
                rem.starts_with(b"jp-relatedposts")
                    || rem.starts_with(b"jp-post-flair")
                    || rem.starts_with(b"jobs-career-wrapper")
            }
            b'l' => {
                rem.starts_with(b"labstabs")
                    || rem.starts_with(b"latest-content")
                    || rem.starts_with(b"linkstack")
                    || rem.starts_with(b"link-stack")
                    || rem.starts_with(b"link-footer")
                    || rem.starts_with(b"layout-mode-menu")
            }
            b'm' => {
                rem.starts_with(b"most-popular")
                    || rem.starts_with(b"more-about")
                    || rem.starts_with(b"modal-republish")
            }
            b'n' => {
                rem.starts_with(b"newsletter-signup")
                    || rem.starts_with(b"newsletter-box")
                    || rem.starts_with(b"newsletter-form")
                    || rem.starts_with(b"newsletter-promo")
            }
            b'o' => rem.starts_with(b"onetrust"),
            b'p' => {
                rem.starts_with(b"paywall-prompt")
                    || rem.starts_with(b"paywall-bar")
                    || rem.starts_with(b"paywall-modal")
                    || rem.starts_with(b"paywall-inline-barrier")
                    || rem.starts_with(b"promo-banner")
                    || rem.starts_with(b"promo-article")
                    || rem.starts_with(b"popup-inner")
            }
            b'r' => {
                rem.starts_with(b"related-posts")
                    || rem.starts_with(b"related-articles")
                    || rem.starts_with(b"related-content")
                    || rem.starts_with(b"related-topics")
                    || rem.starts_with(b"recirc-list")
                    || rem.starts_with(b"recirc-most-popular")
                    || rem.starts_with(b"relposts")
                    || rem.starts_with(b"right-rail")
            }
            b's' => {
                rem.starts_with(b"subscribe-widget")
                    || rem.starts_with(b"subscription-box")
                    || rem.starts_with(b"skip-to-content")
                    || rem.starts_with(b"skip-link")
                    || rem.starts_with(b"share-links")
                    || rem.starts_with(b"share-icons")
                    || rem.starts_with(b"sharetools")
                    || rem.starts_with(b"social-media-links")
                    || rem.starts_with(b"side-content")
                    || rem.starts_with(b"sidebar-content")
                    || rem.starts_with(b"server-banner")
            }
            b't' => {
                rem.starts_with(b"toast-notification")
                    || rem.starts_with(b"tag-cloud")
                    || rem.starts_with(b"tagcloud")
                    || rem.starts_with(b"top-promo")
            }
            b'w' => rem.starts_with(b"wpdiscuz") || rem.starts_with(b"wpd-editor"),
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
pub(crate) fn is_clutter_exact_id(id_attr: &str) -> bool {
    matches!(
        id_attr,
        "comments"
            | "respond"
            | "sidebar"
            | "labstabs"
            | "dropdown_content_lang"
            | "wpdcom"
            | "footer"
            | "mobile-nav"
            | "navigation"
            | "popup"
    )
}

#[inline]
fn bytes_is_explicit_comment_or_sidebar(b: &[u8]) -> bool {
    let mut i = 0;
    while i < b.len() {
        let rem = &b[i..];
        let matched = match b[i] {
            b'a' => rem.starts_with(b"articlecomments"),
            b'c' => {
                rem.starts_with(b"comment-list")
                    || rem.starts_with(b"commentlist")
                    || rem.starts_with(b"comments-list")
                    || rem.starts_with(b"comments-area")
                    || rem.starts_with(b"comment-respond")
                    || rem.starts_with(b"comment-widget")
                    || rem.starts_with(b"comment-thread")
                    || rem.starts_with(b"comments-body")
                    || rem.starts_with(b"comments-nest")
            }
            b's' => rem.starts_with(b"side-content") || rem.starts_with(b"sidebar-content"),
            b'w' => rem.starts_with(b"wpdiscuz"),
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
pub(crate) fn is_explicit_comment_or_sidebar(cls: &str, id_attr: &str) -> bool {
    if matches!(id_attr, "comments" | "respond" | "sidebar" | "wpdcom") {
        return true;
    }
    for s in [cls, id_attr] {
        let raw = s.as_bytes();
        if raw.len() < 8 {
            continue;
        }
        if !raw.iter().any(|b| b.is_ascii_uppercase()) {
            if bytes_is_explicit_comment_or_sidebar(raw) {
                return true;
            }
        } else if raw.len() <= 256 {
            let mut buf = [0u8; 256];
            for (dst, &src) in buf[..raw.len()].iter_mut().zip(raw) {
                *dst = src.to_ascii_lowercase();
            }
            if bytes_is_explicit_comment_or_sidebar(&buf[..raw.len()]) {
                return true;
            }
        } else if bytes_is_explicit_comment_or_sidebar(s.to_ascii_lowercase().as_bytes()) {
            return true;
        }
    }
    false
}

#[inline]
pub(crate) fn str_matches_clutter_partial(s: &str) -> bool {
    let raw = s.as_bytes();
    if raw.len() < 7 {
        return false;
    }
    if !raw.iter().any(|b| b.is_ascii_uppercase()) {
        return bytes_matches_clutter_partial(raw);
    }
    if raw.len() <= 256 {
        let mut buf = [0u8; 256];
        for (dst, &src) in buf[..raw.len()].iter_mut().zip(raw) {
            *dst = src.to_ascii_lowercase();
        }
        bytes_matches_clutter_partial(&buf[..raw.len()])
    } else {
        let lower = s.to_ascii_lowercase();
        bytes_matches_clutter_partial(lower.as_bytes())
    }
}

const CODE_GUTTER_CLASSES: &[&str] = &[
    "hljs-ln-numbers",
    "line-numbers-rows",
    "linenos",
    "lineno",
    "code-line-number",
    "line-number",
    "gutter",
];

const COPY_UI_PATTERNS: &[&str] = &[
    "copy-code",
    "copy-button",
    "copy-btn",
    "clipboard-copy",
    "code-copy",
];

const HEADING_ANCHOR_CLASSES: &[&str] = &[
    "headerlink",
    "header-anchor",
    "hash-link",
    "heading-anchor",
    "anchor-link",
];

/// Run early standardization BEFORE `<script>`/`<style>` removal (so MathJax `<script type="math/tex">`
/// and KaTeX `<annotation encoding="application/x-tex">` are still intact!).
/// Zero-cost early return when `doc.has_math_hint == false`.
pub fn standardize_pre_clean(doc: &mut Document) {
    if !doc.has_math_hint {
        return;
    }
    let nodes = doc.descendants(doc.root);
    for id in nodes {
        if !doc.is_live(id) {
            continue;
        }
        let Some(tag) = doc.tag(id) else {
            continue;
        };

        if tag == "script"
            && let Some(ty) = doc.attr(id, "type")
                && ascii_contains_ignore_case(ty, "math/tex") {
                    let display = ascii_contains_ignore_case(ty, "mode=display");
                    let latex = doc.collect_text(id, "").trim().to_string();
                    if !latex.is_empty() {
                        replace_with_math_node(doc, id, &latex, display);
                        continue;
                    }
                }

        if matches!(tag, "span" | "div" | "mjx-container" | "math") {
            let is_katex_display = doc.classes(id).any(|c| c.eq_ignore_ascii_case("katex-display"));
            let is_mwe_math = doc.classes(id).any(|c| c.eq_ignore_ascii_case("mwe-math-element"));
            let is_katex = is_katex_display
                || is_mwe_math
                || doc.classes(id).any(|c| c.eq_ignore_ascii_case("katex"))
                || tag == "mjx-container"
                || tag == "math";
            if is_katex {
                let display = is_katex_display
                    || doc.attr(id, "display").map(|d| d.eq_ignore_ascii_case("block")).unwrap_or(false)
                    || doc.attr(id, "display") == Some("true")
                    || (is_mwe_math && doc.classes(id).any(|c| c.eq_ignore_ascii_case("mwe-math-element-block")));
                if let Some(latex) = extract_tex_annotation(doc, id) {
                    replace_with_math_node(doc, id, &latex, display);
                    continue;
                }
            }
        }
    }
    doc.has_math_hint = false;
}

/// Run DOM standardization during cleaning (lazy images, code gutters/copy UI, heading anchors,
/// modern callouts, and safe partial-selector clutter removal) using O(1)-space cursor traversal.
pub fn standardize_dom(doc: &mut Document, root: NodeId, base: &str, strip_clutter: bool) -> bool {
    let mut removed = false;
    let mut total_text_len: Option<usize> = None;
    let mut cur = doc.nodes[root].first_child();

    while let Some(id) = cur {
        if !doc.is_live(id) {
            cur = doc.next_after_subtree(id, root);
            continue;
        }
        let e = match doc.nodes[id].kind {
            NodeKind::Element(e) => e,
            _ => {
                cur = doc.next_after_subtree(id, root);
                continue;
            }
        };
        let tag = e.tag;
        let has_attrs = e.first_attr != NO_ATTR;

        // 1. Safe modern clutter removal (Defuddle partial-selector safeguard:
        // never drop containers that wrap <main>/<article> or > 50% of page text).
        if strip_clutter
            && has_attrs
            && !matches!(tag, Atom::HTML | Atom::BODY | Atom::MAIN | Atom::ARTICLE)
            && matches_clutter_partial_attrs(doc, e.first_attr)
            && !doc.has_descendant_atom(id, MAIN_ARTICLE_ATOMS)
        {
            let total = *total_text_len.get_or_insert_with(|| doc.visible_text_len(root));
            let sub_len = doc.visible_text_len(id);
            if total == 0 || sub_len * 2 < total {
                let next = doc.next_after_subtree(id, root);
                doc.decompose(id);
                removed = true;
                cur = next;
                continue;
            }
        }

        if has_attrs
            && matches!(tag, Atom::SPAN | Atom::DIV | Atom::TD | Atom::TH | Atom::ASIDE)
            && let Some(cls) = doc.attr_atom(id, Atom::CLASS)
            && !cls.is_empty()
            && (is_code_gutter_cls(doc, id, cls) || is_copy_ui_cls(doc, id, cls))
        {
            let next = doc.next_after_subtree(id, root);
            doc.decompose(id);
            removed = true;
            cur = next;
            continue;
        }

        if tag == Atom::A
            && has_attrs
            && let Some(href) = doc.attr_atom(id, Atom::HREF)
            && href.trim().starts_with('#')
            && doc.has_ancestor_atom(id, HEADING_ATOMS)
        {
            let text = doc.normalized_text(id);
            let is_symbol_only = matches!(text.as_str(), "" | "#" | "¶" | "§" | "🔗" | "Link");
            let is_anchor_class = !is_symbol_only
                && doc.classes(id).any(|c| {
                    HEADING_ANCHOR_CLASSES
                        .iter()
                        .any(|pat| c.eq_ignore_ascii_case(pat))
                });
            if is_symbol_only || (is_anchor_class && text.chars().count() <= 2) {
                let next = doc.next_after_subtree(id, root);
                doc.decompose(id);
                removed = true;
                cur = next;
                continue;
            }
        }

        if tag == Atom::IMG {
            upgrade_lazy_img(doc, id, base);
            cur = doc.next_after_subtree(id, root);
            continue;
        }

        let mut descend = true;
        if has_attrs && matches!(tag, Atom::DIV | Atom::ASIDE | Atom::BLOCKQUOTE) {
            if let Some(kind) = detect_callout_kind(doc, id) {
                doc.set_attr(id, "data-warkdown-callout", kind);
                doc.has_callout = true;
            }
        } else if tag == Atom::PRE {
            normalize_pre_code(doc, id);
            descend = false;
        }

        cur = doc.next_in_subtree(id, root, descend);
    }
    removed
}

fn clean_mediawiki_alttext(raw: &str) -> String {
    let mut s = raw.trim();
    if let Some(inner) = s.strip_prefix('{').and_then(|r| r.strip_suffix('}')) {
        s = inner.trim();
    }
    if let Some(rest) = s.strip_prefix("\\displaystyle") {
        s = rest.trim();
    }
    s.to_string()
}

fn extract_tex_annotation(doc: &Document, root: NodeId) -> Option<String> {
    if let Some(dl) = doc.attr_atom(root, Atom::DATA_LATEX).or_else(|| doc.attr_atom(root, Atom::DATA_MATH)) {
        let t = dl.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    if doc.tag_atom(root) == Some(Atom::MATH)
        && let Some(alt) = doc.attr_atom(root, Atom::ALTTEXT)
    {
        let cleaned = clean_mediawiki_alttext(alt);
        if !cleaned.is_empty() {
            return Some(cleaned);
        }
    }
    let mut alttext_fallback: Option<String> = None;
    let mut cur = doc.nodes[root].first_child();
    while let Some(id) = cur {
        let live = doc.is_live(id);
        if live {
            match doc.tag_atom(id) {
                Some(Atom::ANNOTATION) => {
                    let enc = doc.attr_atom(id, Atom::ENCODING).unwrap_or("");
                    if enc.is_empty()
                        || ascii_contains_ignore_case(enc, "tex")
                        || ascii_contains_ignore_case(enc, "latex")
                    {
                        let t = doc.collect_text(id, "").trim().to_string();
                        if !t.is_empty() {
                            return Some(t);
                        }
                    }
                }
                Some(Atom::MATH) if alttext_fallback.is_none() => {
                    if let Some(alt) = doc.attr_atom(id, Atom::ALTTEXT) {
                        let cleaned = clean_mediawiki_alttext(alt);
                        if !cleaned.is_empty() {
                            alttext_fallback = Some(cleaned);
                        }
                    }
                }
                _ => {}
            }
        }
        cur = doc.next_in_subtree(id, root, live);
    }
    alttext_fallback
}

fn replace_with_math_node(doc: &mut Document, id: NodeId, latex: &str, display: bool) {
    let mode = if display { "display" } else { "inline" };
    let replacement = doc.alloc_element("warkdown-math", &[("data-warkdown-math", mode)]);
    let txt = doc.alloc_text(latex);
    doc.append_child(replacement, txt);
    doc.insert_before(id, replacement);
    doc.decompose(id);
}

#[inline]
fn matches_clutter_partial_attrs(doc: &Document, first_attr: u32) -> bool {
    let mut cur = first_attr;
    while cur != NO_ATTR {
        let entry = doc.attrs[cur as usize];
        if (entry.key == Atom::CLASS || entry.key == Atom::ID)
            && str_matches_clutter_partial(doc.span_str(entry.val))
        {
            return true;
        }
        cur = entry.next;
    }
    false
}

pub(crate) fn is_code_gutter_cls(doc: &Document, id: NodeId, cls: &str) -> bool {
    let has_gutter_class = cls
        .split_ascii_whitespace()
        .any(|c| CODE_GUTTER_CLASSES.iter().any(|g| c.eq_ignore_ascii_case(g)));
    if !has_gutter_class {
        return false;
    }
    doc.has_ancestor_atom(id, CODE_CONTEXT_ATOMS)
        || doc.nodes[id]
            .parent()
            .and_then(|p| doc.attr_atom(p, Atom::CLASS))
            .map(|c| {
                ascii_contains_ignore_case(c, "highlight") || ascii_contains_ignore_case(c, "code")
            })
            .unwrap_or(false)
}

pub(crate) fn is_copy_ui_cls(doc: &Document, id: NodeId, cls: &str) -> bool {
    COPY_UI_PATTERNS
        .iter()
        .any(|p| ascii_contains_ignore_case(cls, p))
        && doc.normalized_text_len(id) <= 24
}

pub(crate) fn is_heading_anchor_to_drop(doc: &Document, id: NodeId, cls: &str) -> bool {
    if !doc.has_ancestor_atom(id, HEADING_ATOMS) {
        return false;
    }
    let text = doc.normalized_text(id);
    let is_symbol_only = matches!(text.as_str(), "" | "#" | "¶" | "§" | "🔗" | "Link");
    if is_symbol_only {
        return true;
    }
    !cls.is_empty()
        && text.chars().count() <= 2
        && cls.split_ascii_whitespace().any(|c| {
            HEADING_ANCHOR_CLASSES
                .iter()
                .any(|pat| c.eq_ignore_ascii_case(pat))
        })
}

fn pick_best_srcset_url(srcset: &str) -> Option<String> {
    let mut best_url: Option<&str> = None;
    let mut best_weight: f64 = -1.0;

    for candidate in srcset.split(',') {
        let mut parts = candidate.split_whitespace();
        let Some(u) = parts.next() else {
            continue;
        };
        if u.is_empty() || url::is_data_url(u) {
            continue;
        }
        let weight = match parts.next() {
            Some(desc) => {
                if let Some(w) = desc.strip_suffix('w').or_else(|| desc.strip_suffix('W')) {
                    w.parse::<f64>().unwrap_or(1.0)
                } else if let Some(x) = desc.strip_suffix('x').or_else(|| desc.strip_suffix('X')) {
                    x.parse::<f64>().unwrap_or(1.0) * 1000.0
                } else {
                    1.0
                }
            }
            None => 1.0,
        };
        if weight > best_weight {
            best_weight = weight;
            best_url = Some(u);
        }
    }
    best_url.map(|s| s.to_string())
}

pub(crate) fn upgrade_lazy_img(doc: &mut Document, img: NodeId, base: &str) {
    let cur_src = doc.attr(img, "src").unwrap_or("").trim();
    let needs_upgrade = cur_src.is_empty()
        || url::is_data_url(cur_src)
        || ascii_contains_ignore_case(cur_src, "placeholder")
        || ascii_contains_ignore_case(cur_src, "spacer.gif");

    if !needs_upgrade {
        return;
    }

    for attr_name in ["data-src", "data-original", "data-lazy-src", "data-actualsrc"] {
        if let Some(val) = doc.attr(img, attr_name) {
            let v = val.trim();
            if !v.is_empty() && !url::is_data_url(v) {
                let resolved = url::resolve(base, v);
                doc.set_attr(img, "src", resolved);
                return;
            }
        }
    }

    for attr_name in ["data-srcset", "srcset"] {
        if let Some(ss) = doc.attr(img, attr_name)
            && let Some(best) = pick_best_srcset_url(ss) {
                let resolved = url::resolve(base, &best);
                doc.set_attr(img, "src", resolved);
                return;
            }
    }

    if let Some(parent) = doc.nodes[img].parent()
        && doc.tag(parent) == Some("picture") {
            let mut ch = doc.nodes[parent].first_child();
            while let Some(c) = ch {
                if doc.is_live(c) && doc.tag(c) == Some("source")
                    && let Some(ss) = doc.attr(c, "srcset").or_else(|| doc.attr(c, "data-srcset"))
                        && let Some(best) = pick_best_srcset_url(ss) {
                            let resolved = url::resolve(base, &best);
                            doc.set_attr(img, "src", resolved);
                            return;
                        }
                ch = doc.nodes[c].next_sibling();
            }
        }
}

fn detect_callout_kind(doc: &Document, id: NodeId) -> Option<&'static str> {
    let dc = doc.attr_atom(id, Atom::DATA_CALLOUT).unwrap_or("");
    let cls = doc.attr_atom(id, Atom::CLASS).unwrap_or("");
    detect_callout_from_attrs(dc, cls)
}

pub(crate) fn detect_callout_from_attrs(dc: &str, cls: &str) -> Option<&'static str> {
    if !dc.is_empty() {
        return map_callout_label(dc);
    }
    if cls.is_empty() {
        return None;
    }

    if ascii_contains_ignore_case(cls, "markdown-alert") {
        for token in cls.split_ascii_whitespace() {
            if let Some(rest) = token.to_ascii_lowercase().strip_prefix("markdown-alert-")
                && let Some(k) = map_callout_label(rest) {
                    return Some(k);
                }
        }
    }

    if ascii_contains_ignore_case(cls, "admonition") || ascii_contains_ignore_case(cls, "callout") {
        for token in cls.split_ascii_whitespace() {
            let lower = token.to_ascii_lowercase();
            let stripped = lower
                .strip_prefix("admonition-")
                .or_else(|| lower.strip_prefix("callout-"))
                .or_else(|| lower.strip_prefix("alert--"))
                .unwrap_or(&lower);
            if let Some(k) = map_callout_label(stripped) {
                return Some(k);
            }
        }
    }

    None
}

fn map_callout_label(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "note" | "info" => Some("NOTE"),
        "tip" | "hint" | "success" => Some("TIP"),
        "important" => Some("IMPORTANT"),
        "warning" | "warn" | "attention" => Some("WARNING"),
        "caution" | "danger" | "error" => Some("CAUTION"),
        _ => None,
    }
}

/// Normalize modern code blocks (`data-language`, `data-lang`, and Shiki line-per-`<span>` newlines).
pub(crate) fn normalize_pre_code(doc: &mut Document, pre_id: NodeId) {
    let code_node = doc.find_first_atom(pre_id, Atom::CODE);
    let mut lang: Option<String> = None;
    let probe_nodes = [Some(pre_id), code_node, doc.nodes[pre_id].parent()];
    for n in probe_nodes.into_iter().flatten() {
        if !doc.has_attrs(n) {
            continue;
        }
        for attr in [
            Atom::DATA_LANGUAGE,
            Atom::DATA_LANG,
            Atom::DATA_CODE_LANG,
            Atom::DATA_SYNTAX,
        ] {
            if let Some(v) = doc.attr_atom(n, attr) {
                let cleaned = collapse_whitespace(v).to_ascii_lowercase();
                if !cleaned.is_empty() && cleaned != "text" && cleaned != "plaintext" {
                    lang = Some(cleaned);
                    break;
                }
            }
        }
        if lang.is_some() {
            break;
        }
    }
    if let Some(l) = lang {
        doc.set_attr(pre_id, "data-warkdown-lang", l);
    }

    // 2. Shiki / Expressive Code / GitHub wrap each line in `<span class="line">...</span>` or
    // `<div class="ec-line">` with no `\n` between siblings. Insert `\n` between consecutive line elements
    // with zero Vec/String heap allocations!
    let container = code_node.unwrap_or(pre_id);
    let mut prev_line: Option<NodeId> = None;
    let mut ch = doc.nodes[container].first_child();
    while let Some(c) = ch {
        let next = doc.nodes[c].next_sibling();
        if doc.is_live(c)
            && matches!(doc.tag_atom(c), Some(Atom::SPAN | Atom::DIV))
            && doc
                .classes(c)
                .any(|cl| matches!(cl, "line" | "ec-line" | "code-line" | "cl"))
        {
            if let Some(prev) = prev_line {
                let ends_nl = doc.ends_with_byte(prev, b'\n');
                let next_starts_nl = doc.nodes[prev]
                    .next_sibling()
                    .and_then(|ns| doc.text_data(ns).map(|s| s.starts_with('\n')))
                    .unwrap_or(false);
                if !ends_nl && !next_starts_nl {
                    let nl = doc.alloc_text("\n");
                    doc.append_child(prev, nl);
                }
            }
            prev_line = Some(c);
        }
        ch = next;
    }
}
