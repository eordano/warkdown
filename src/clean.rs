//! DOM cleaning and page title extraction (zero per-node String churn).

use crate::dom::{
    ascii_contains_ignore_case, collapse_whitespace, style_has_decl, Atom, Document, NodeId,
    NodeKind, NO_ATTR,
};
use crate::standardize;
use crate::url;

const ARTICLE_MAIN_ATOMS: &[Atom] = &[Atom::ARTICLE, Atom::MAIN];

pub const ALWAYS_DROP: &[&str] = &[
    "script", "style", "noscript", "template", "svg", "canvas", "iframe", "object", "embed",
    "button", "input", "select", "textarea", "link", "meta", "dialog",
];

pub const CHROME_TAGS: &[&str] = &["nav", "aside"];

pub const CHROME_ROLES: &[&str] = &[
    "navigation",
    "banner",
    "contentinfo",
    "complementary",
    "search",
    "menu",
    "menubar",
    "toolbar",
];

/// Zero-allocation case-insensitive match for `sr-only|visually-?hidden|screen-reader`.
#[inline]
pub fn is_screen_reader_class(cls: &str) -> bool {
    ascii_contains_ignore_case(cls, "sr-only")
        || ascii_contains_ignore_case(cls, "visually-hidden")
        || ascii_contains_ignore_case(cls, "visuallyhidden")
        || ascii_contains_ignore_case(cls, "screen-reader")
}

#[inline]
fn is_small_dim(val: &str) -> bool {
    let trimmed = val.trim();
    !trimmed.is_empty()
        && trimmed.bytes().all(|b| b.is_ascii_digit())
        && trimmed.parse::<u32>().map(|n| n <= 64).unwrap_or(false)
}

/// True if an `<img>` has an explicit numeric `width` or `height` <= 64.
pub fn is_small_image(doc: &Document, id: NodeId) -> bool {
    for attr in [Atom::WIDTH, Atom::HEIGHT] {
        if let Some(val) = doc.attr_atom(id, attr)
            && is_small_dim(val)
        {
            return true;
        }
    }
    false
}

/// Extract document title from `<meta property="og:title">`, `<title>`, or `<h1>`.
pub fn page_title(doc: &Document) -> String {
    // Fast path: when all <meta> live inside <head> (99.9% of pages), scan <head> first
    // so we don't walk a 20,000-node <body> just to confirm there is no og:title there!
    if !doc.has_body_meta_or_ldjson
        && let Some(head) = doc.head {
            let mut title_el: Option<NodeId> = None;
            let mut cur = doc.nodes[head].first_child();
            while let Some(id) = cur {
                let live = doc.is_live(id);
                if live {
                    match doc.tag(id) {
                        Some("meta") if doc.attr(id, "property") == Some("og:title") => {
                            if let Some(content) = doc.attr(id, "content") {
                                let v = collapse_whitespace(content);
                                if !v.is_empty() {
                                    return truncate_chars(&v, 300);
                                }
                            }
                        }
                        Some("title") if title_el.is_none() => {
                            title_el = Some(id);
                        }
                        _ => {}
                    }
                }
                cur = doc.next_in_subtree(id, head, live);
            }
            if let Some(id) = title_el {
                let v = doc.normalized_text(id);
                if !v.is_empty() {
                    return truncate_chars(&v, 300);
                }
            }
            if let Some(h1) = doc.find_first_tag(doc.root, "h1") {
                let v = doc.normalized_text(h1);
                if !v.is_empty() {
                    return truncate_chars(&v, 300);
                }
            }
            return String::new();
        }

    let mut og_title: Option<String> = None;
    let mut title_el: Option<NodeId> = None;
    let mut h1_el: Option<NodeId> = None;

    let mut cur = doc.nodes[doc.root].first_child();
    while let Some(id) = cur {
        let live = doc.is_live(id);
        if live {
            match doc.tag(id) {
                Some("meta") if og_title.is_none() && doc.attr(id, "property") == Some("og:title") => {
                    if let Some(content) = doc.attr(id, "content") {
                        let v = collapse_whitespace(content);
                        if !v.is_empty() {
                            og_title = Some(truncate_chars(&v, 300));
                            break;
                        }
                    }
                }
                Some("title") if title_el.is_none() => {
                    title_el = Some(id);
                }
                Some("h1") if h1_el.is_none() => {
                    h1_el = Some(id);
                }
                _ => {}
            }
        }
        cur = doc.next_in_subtree(id, doc.root, live);
    }

    if let Some(t) = og_title {
        return t;
    }
    if let Some(id) = title_el {
        let v = doc.normalized_text(id);
        if !v.is_empty() {
            return truncate_chars(&v, 300);
        }
    }
    if let Some(id) = h1_el {
        let v = doc.normalized_text(id);
        if !v.is_empty() {
            return truncate_chars(&v, 300);
        }
    }
    String::new()
}

pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => s[..idx].to_string(),
        None => s.to_string(),
    }
}

/// Collect direct table-structure nodes belonging to `table` without descending into nested tables.
fn own_table_nodes(doc: &Document, table: NodeId) -> Vec<NodeId> {
    let mut own = Vec::new();
    let mut cur = doc.nodes[table].first_child();
    while let Some(id) = cur {
        if !doc.is_live(id) || doc.tag(id) == Some("table") {
            cur = doc.next_after_subtree(id, table);
            continue;
        }
        if matches!(
            doc.tag(id),
            Some("tr" | "td" | "th" | "tbody" | "thead" | "tfoot")
        ) {
            own.push(id);
        }
        cur = doc.next_in_subtree(id, table, true);
    }
    own
}

/// Clean an HTML document in-place starting at `doc.root`.
pub fn clean(doc: &mut Document, base: &str, chrome: bool) {
    clean_root(doc, doc.root, base, chrome);
}

/// Clean an HTML subtree in-place starting at `root` (O(1)-space cursor traversal).
/// Returns `true` if any node was removed or modified structurally (so callers know if text length changed).
pub fn clean_root(doc: &mut Document, root: NodeId, base: &str, chrome: bool) -> bool {
    let mut removed = false;
    if doc.has_math_hint {
        standardize::standardize_pre_clean(doc);
        removed = true;
    }
    if standardize::standardize_dom(doc, root, base, chrome) {
        removed = true;
    }

    let mut tables: Vec<NodeId> = Vec::new();
    let mut root_text_len: Option<usize> = None;
    let mut cur = doc.nodes[root].first_child();

    while let Some(id) = cur {
        if !doc.is_live(id) {
            cur = doc.next_after_subtree(id, root);
            continue;
        }
        let e = match doc.nodes[id].kind {
            NodeKind::Comment(_) => {
                let next = doc.next_after_subtree(id, root);
                doc.decompose(id);
                cur = next;
                continue;
            }
            NodeKind::Element(e) => e,
            _ => {
                cur = doc.next_after_subtree(id, root);
                continue;
            }
        };
        let tag = e.tag;

        // Drop <form> unless it wraps >= 50% of the page's visible text (>= 80 chars, e.g. Google Forms/surveys)
        if tag == Atom::FORM {
            let keep_form = if doc.has_non_whitespace_text(id) {
                let total = *root_text_len.get_or_insert_with(|| doc.visible_text_len(root));
                let sub = doc.visible_text_len(id);
                sub >= 80 && sub * 2 >= total
            } else {
                false
            };
            if !keep_form {
                let next = doc.next_after_subtree(id, root);
                doc.decompose(id);
                removed = true;
                cur = next;
                continue;
            }
        }
        if matches!(
            tag,
            Atom::SCRIPT
                | Atom::STYLE
                | Atom::NOSCRIPT
                | Atom::TEMPLATE
                | Atom::SVG
                | Atom::CANVAS
                | Atom::IFRAME
                | Atom::OBJECT
                | Atom::EMBED
                | Atom::BUTTON
                | Atom::INPUT
                | Atom::SELECT
                | Atom::TEXTAREA
                | Atom::LINK
                | Atom::META
                | Atom::DIALOG
        ) || (chrome && matches!(tag, Atom::NAV | Atom::ASIDE))
            || (chrome
                && matches!(tag, Atom::HEADER | Atom::FOOTER)
                && !doc.has_ancestor_atom(id, ARTICLE_MAIN_ATOMS))
        {
            let next = doc.next_after_subtree(id, root);
            doc.decompose(id);
            removed = true;
            cur = next;
            continue;
        }

        if e.first_attr != NO_ATTR {
            let mut drop = false;
            let mut href_idx = NO_ATTR;
            let mut src_idx = NO_ATTR;
            let mut acur = e.first_attr;
            while acur != NO_ATTR {
                let entry = doc.attrs[acur as usize];
                match entry.key {
                    Atom::HIDDEN => {
                        drop = true;
                        break;
                    }
                    Atom::ARIA_HIDDEN if doc.span_str(entry.val) == "true" => {
                        drop = true;
                        break;
                    }
                    Atom::STYLE if style_has_decl(doc.span_str(entry.val), "display:none") => {
                        drop = true;
                        break;
                    }
                    Atom::CLASS
                        if doc
                            .span_str(entry.val)
                            .split_ascii_whitespace()
                            .any(is_screen_reader_class) =>
                    {
                        drop = true;
                        break;
                    }
                    Atom::ROLE
                        if chrome
                            && matches!(
                                doc.span_str(entry.val),
                                "navigation"
                                    | "banner"
                                    | "contentinfo"
                                    | "complementary"
                                    | "search"
                                    | "menu"
                                    | "menubar"
                                    | "toolbar"
                            ) =>
                    {
                        drop = true;
                        break;
                    }
                    Atom::WIDTH | Atom::HEIGHT
                        if tag == Atom::IMG && is_small_dim(doc.span_str(entry.val)) =>
                    {
                        drop = true;
                        break;
                    }
                    Atom::HREF if tag == Atom::A && href_idx == NO_ATTR => {
                        href_idx = acur;
                    }
                    Atom::SRC if tag == Atom::IMG && src_idx == NO_ATTR => {
                        src_idx = acur;
                    }
                    _ => {}
                }
                acur = entry.next;
            }

            if drop {
                let next = doc.next_after_subtree(id, root);
                doc.decompose(id);
                removed = true;
                cur = next;
                continue;
            }

            if href_idx != NO_ATTR {
                let href = doc.span_str(doc.attrs[href_idx as usize].val).trim();
                if href.is_empty() || href.starts_with('#') || url::has_unsafe_scheme(href) {
                    doc.remove_attr(id, "href");
                } else if !url::is_http_url(href) || href.contains("/.") {
                    doc.resolve_attr_entry_url(href_idx, base);
                }
            } else if src_idx != NO_ATTR {
                let src = doc.span_str(doc.attrs[src_idx as usize].val).trim();
                if src.is_empty() || url::is_data_url(src) {
                    if !src.is_empty() {
                        doc.attrs[src_idx as usize].val = crate::dom::TextSpan::EMPTY;
                    }
                } else if !url::is_http_url(src) || src.contains("/.") {
                    doc.resolve_attr_entry_url(src_idx, base);
                }
            }
        }

        if tag == Atom::TABLE && doc.has_table {
            tables.push(id);
        }

        cur = doc.next_in_subtree(id, root, true);
    }

    if !doc.has_table || tables.is_empty() {
        return removed;
    }

    for table in tables {
        if !doc.is_live(table) {
            continue;
        }
        let own = own_table_nodes(doc, table);
        let is_layout = own.iter().all(|&r| {
            if doc.tag(r) != Some("tr") {
                return true;
            }
            let mut cells = 0usize;
            let mut ch = doc.nodes[r].first_child();
            while let Some(c) = ch {
                if doc.is_live(c) && matches!(doc.tag(c), Some("td" | "th")) {
                    cells += 1;
                    if cells > 1 {
                        return false;
                    }
                }
                ch = doc.nodes[c].next_sibling();
            }
            true
        });

        if is_layout {
            for &c in &own {
                if !doc.is_live(c) {
                    continue;
                }
                if matches!(doc.tag(c), Some("td" | "th")) {
                    doc.rename(c, "div");
                } else {
                    doc.unwrap_node(c);
                }
            }
            doc.rename(table, "div");
        }
    }
    removed
}
