//! DOM cleaning and page title extraction (zero per-node String churn).

use crate::dom::{
    ascii_contains_ignore_case, collapse_whitespace, style_hides_element, Atom, Document, NodeId,
    NodeKind, NO_ATTR,
};
use crate::standardize;
use crate::url;

const ARTICLE_MAIN_ATOMS: &[Atom] = &[Atom::ARTICLE, Atom::MAIN];

pub const ALWAYS_DROP: &[&str] = &[
    "script", "style", "noscript", "template", "svg", "canvas", "iframe", "object", "embed",
    "button", "input", "select", "textarea", "link", "meta", "dialog", "audio", "video",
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
    "dialog",
    "alertdialog",
];

/// Zero-allocation case-insensitive match for `sr-only|visually-?hidden|screen-reader|element-invisible`.
#[inline]
pub fn is_screen_reader_class(cls: &str) -> bool {
    ascii_contains_ignore_case(cls, "sr-only")
        || ascii_contains_ignore_case(cls, "visually-hidden")
        || ascii_contains_ignore_case(cls, "visuallyhidden")
        || ascii_contains_ignore_case(cls, "screen-reader")
        || ascii_contains_ignore_case(cls, "element-invisible")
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

/// Resolve the effective base URL for relative links and images:
/// 1. Explicit `base` (resolved against `<base href>` if present).
/// 2. If `base` is still empty (e.g. piped stdin or local HTML file), auto-detect from
///    `<link rel="canonical">`, `<meta property="og:url">`, or `<meta name="twitter:url">`.
pub fn resolve_base_url(doc: &Document, base: &str) -> String {
    let mut resolved = base.trim().to_string();
    if doc.has_base
        && let Some(base_el) = doc.find_first_atom(doc.root, Atom::BASE)
        && let Some(href) = doc.attr_atom(base_el, Atom::HREF)
    {
        let trimmed = href.trim();
        if !trimmed.is_empty() {
            resolved = url::resolve(&resolved, trimmed);
        }
    }
    if !resolved.is_empty() {
        return resolved;
    }

    let search_root = doc.head.unwrap_or(doc.root);
    let mut og_url: Option<String> = None;
    let mut twitter_url: Option<String> = None;
    let mut cur = doc.nodes[search_root].first_child();
    while let Some(id) = cur {
        let live = doc.is_live(id);
        if live
            && let NodeKind::Element(e) = doc.nodes[id].kind
        {
            if e.tag == Atom::LINK {
                if let Some(rel) = doc.attr_atom(id, Atom::REL)
                    && rel
                        .split_ascii_whitespace()
                        .any(|tok| tok.eq_ignore_ascii_case("canonical"))
                    && let Some(href) = doc.attr_atom(id, Atom::HREF)
                {
                    let trimmed = href.trim();
                    if url::is_http_url(trimmed) {
                        return trimmed.to_string();
                    }
                }
            } else if e.tag == Atom::META {
                if og_url.is_none()
                    && let Some(prop) = doc.attr_atom(id, Atom::PROPERTY)
                    && prop.eq_ignore_ascii_case("og:url")
                    && let Some(content) = doc.attr_atom(id, Atom::CONTENT)
                {
                    let trimmed = content.trim();
                    if url::is_http_url(trimmed) {
                        og_url = Some(trimmed.to_string());
                    }
                } else if twitter_url.is_none()
                    && let Some(name) = doc.attr_atom(id, Atom::NAME)
                    && name.eq_ignore_ascii_case("twitter:url")
                    && let Some(content) = doc.attr_atom(id, Atom::CONTENT)
                {
                    let trimmed = content.trim();
                    if url::is_http_url(trimmed) {
                        twitter_url = Some(trimmed.to_string());
                    }
                }
            }
        }
        cur = doc.next_in_subtree(id, search_root, live);
    }

    og_url.or(twitter_url).unwrap_or_default()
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

/// Return true if `root` contains a real `<main>` or full-content `<article>` descendant,
/// ignoring comment/teaser/preview `<article>` cards inside comment lists or recirc widgets.
fn has_real_main_or_article(doc: &Document, root: NodeId) -> bool {
    let mut cur = doc.nodes[root].first_child();
    while let Some(id) = cur {
        if !doc.is_live(id) {
            cur = doc.next_after_subtree(id, root);
            continue;
        }
        if let NodeKind::Element(e) = doc.nodes[id].kind {
            if e.tag == Atom::MAIN {
                return true;
            }
            if e.tag == Atom::ARTICLE {
                let mut is_card_or_comment = false;
                let mut acur = e.first_attr;
                while acur != NO_ATTR {
                    let entry = doc.attrs[acur as usize];
                    let val = doc.span_str(entry.val);
                    match entry.key {
                        Atom::CLASS | Atom::ID
                            if ascii_contains_ignore_case(val, "comment")
                                || ascii_contains_ignore_case(val, "teaser")
                                || ascii_contains_ignore_case(val, "preview")
                                || ascii_contains_ignore_case(val, "related")
                                || ascii_contains_ignore_case(val, "__item")
                                || ascii_contains_ignore_case(val, "-card") =>
                        {
                            is_card_or_comment = true;
                            break;
                        }
                        Atom::DATA_ROLE if val.eq_ignore_ascii_case("comment") => {
                            is_card_or_comment = true;
                            break;
                        }
                        Atom::ITEMPROP if val.eq_ignore_ascii_case("comment") => {
                            is_card_or_comment = true;
                            break;
                        }
                        Atom::DATA_TESTID if val == "post-preview" => {
                            is_card_or_comment = true;
                            break;
                        }
                        Atom::ITEMTYPE if ascii_contains_ignore_case(val, "usercomments") => {
                            is_card_or_comment = true;
                            break;
                        }
                        _ => {}
                    }
                    acur = entry.next;
                }
                if !is_card_or_comment {
                    return true;
                }
            }
            cur = doc.next_in_subtree(id, root, true);
        } else {
            cur = doc.next_after_subtree(id, root);
        }
    }
    false
}

/// Infer code language from a URL path extension (for promoted code-viewer `<textarea>`s).
fn code_lang_from_url(base: &str) -> &'static str {
    let no_query = base.split(['?', '#']).next().unwrap_or(base);
    let path = if let Some(idx) = no_query.find("://") {
        let rest = &no_query[idx + 3..];
        let Some(slash) = rest.find('/') else {
            return "";
        };
        &rest[slash + 1..]
    } else {
        no_query
    };
    let last_seg = path.rsplit('/').next().unwrap_or("");
    let Some((_, ext)) = last_seg.rsplit_once('.') else {
        return "";
    };
    match ext.to_ascii_lowercase().as_str() {
        "py" => "python",
        "rs" => "rust",
        "js" | "mjs" | "cjs" => "javascript",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "jsx" => "jsx",
        "sh" | "bash" | "zsh" => "bash",
        "nix" => "nix",
        "go" => "go",
        "rb" => "ruby",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" => "cpp",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "cs" => "csharp",
        "php" => "php",
        "lua" => "lua",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "json" => "json",
        "xml" => "xml",
        "css" => "css",
        "scss" => "scss",
        "sql" => "sql",
        "diff" | "patch" => "diff",
        "ex" | "exs" => "elixir",
        "hs" => "haskell",
        "ml" => "ocaml",
        "zig" => "zig",
        "proto" => "protobuf",
        "csv" => "csv",
        "md" | "markdown" => "markdown",
        _ => "",
    }
}

/// Collect direct table-structure nodes belonging to `table` without descending into nested tables.
fn own_table_nodes(doc: &Document, table: NodeId) -> (Vec<NodeId>, bool, bool) {
    let mut own = Vec::new();
    let mut has_header_or_caption = false;
    let mut has_nested_table = false;
    let mut cur = doc.nodes[table].first_child();
    while let Some(id) = cur {
        if !doc.is_live(id) {
            cur = doc.next_after_subtree(id, table);
            continue;
        }
        if let NodeKind::Element(e) = doc.nodes[id].kind {
            if e.tag == Atom::TABLE {
                has_nested_table = true;
                cur = doc.next_after_subtree(id, table);
                continue;
            }
            if matches!(e.tag, Atom::TH | Atom::THEAD | Atom::CAPTION) {
                has_header_or_caption = true;
            }
            if matches!(
                e.tag,
                Atom::TR | Atom::TD | Atom::TH | Atom::TBODY | Atom::THEAD | Atom::TFOOT
            ) {
                own.push(id);
            }
            cur = doc.next_in_subtree(id, table, true);
        } else {
            cur = doc.next_after_subtree(id, table);
        }
    }
    (own, has_header_or_caption, has_nested_table)
}

/// Clean an HTML document in-place starting at `doc.root`.
pub fn clean(doc: &mut Document, base: &str, chrome: bool) {
    clean_root(doc, doc.root, base, chrome);
}

/// Clean and standardize an HTML subtree in ONE single O(N) cursor traversal.
/// Returns `true` if any node was removed or modified structurally (so callers know if text length changed).
pub fn clean_root(doc: &mut Document, root: NodeId, base: &str, chrome: bool) -> bool {
    let mut removed = false;
    if doc.has_math_hint {
        standardize::standardize_pre_clean(doc);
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
        // Drop <aside> when chrome=true unless it wraps >= 50% of visible text (>= 150 chars, low link density)
        if chrome && tag == Atom::ASIDE {
            let keep_aside = if doc.has_non_whitespace_text(id) {
                let total = *root_text_len.get_or_insert_with(|| doc.visible_text_len(root));
                let sub = doc.visible_text_len(id);
                sub >= 150 && sub * 2 >= total && doc.link_density(id) < 0.4
            } else {
                false
            };
            if !keep_aside {
                let next = doc.next_after_subtree(id, root);
                doc.decompose(id);
                removed = true;
                cur = next;
                continue;
            }
        }
        // Promote hydrated read-only code viewer <textarea> (e.g. GitHub blob viewer) to <pre>.
        if tag == Atom::TEXTAREA
            && doc.attr_atom(id, Atom::ID) == Some("read-only-cursor-text-area")
            && doc.has_non_whitespace_text(id)
        {
            doc.rename_atom(id, Atom::PRE);
            let lang = code_lang_from_url(base);
            if !lang.is_empty() {
                doc.set_attr(id, "data-warkdown-lang", lang);
            }
            cur = doc.next_after_subtree(id, root);
            continue;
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
                | Atom::AUDIO
                | Atom::VIDEO
        ) || (chrome && tag == Atom::NAV)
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
            let mut semantic_comment = false;
            let mut is_post_preview = false;
            let mut href_idx = NO_ATTR;
            let mut src_idx = NO_ATTR;
            let mut cls_span = crate::dom::TextSpan::EMPTY;
            let mut id_span = crate::dom::TextSpan::EMPTY;
            let mut callout_span = crate::dom::TextSpan::EMPTY;
            let mut acur = e.first_attr;
            while acur != NO_ATTR {
                let entry = doc.attrs[acur as usize];
                match entry.key {
                    Atom::HIDDEN => {
                        drop = true;
                        break;
                    }
                    Atom::ARIA_HIDDEN if doc.span_str(entry.val).trim().eq_ignore_ascii_case("true") => {
                        drop = true;
                        break;
                    }
                    Atom::STYLE if style_hides_element(doc.span_str(entry.val)) => {
                        drop = true;
                        break;
                    }
                    Atom::CLASS => {
                        let s = doc.span_str(entry.val);
                        if s.split_ascii_whitespace().any(is_screen_reader_class) {
                            drop = true;
                            break;
                        }
                        if cls_span.is_empty() {
                            cls_span = entry.val;
                        }
                    }
                    Atom::ID if id_span.is_empty() => {
                        id_span = entry.val;
                    }
                    Atom::DATA_CALLOUT if callout_span.is_empty() => {
                        callout_span = entry.val;
                    }
                    Atom::DATA_ROLE
                        if chrome
                            && matches!(doc.span_str(entry.val), "comments" | "comment") =>
                    {
                        semantic_comment = true;
                    }
                    Atom::ITEMPROP
                        if chrome && doc.span_str(entry.val).eq_ignore_ascii_case("comment") =>
                    {
                        semantic_comment = true;
                    }
                    Atom::ITEMTYPE
                        if chrome
                            && ascii_contains_ignore_case(doc.span_str(entry.val), "usercomments") =>
                    {
                        semantic_comment = true;
                    }
                    Atom::DATA_TESTID
                        if chrome && tag == Atom::ARTICLE && doc.span_str(entry.val) == "post-preview" =>
                    {
                        is_post_preview = true;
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
                                    | "dialog"
                                    | "alertdialog"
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

            // Fused standardization: guarded clutter partial-selector / comment-section drop (when chrome=true)
            if chrome && !matches!(tag, Atom::HTML | Atom::BODY | Atom::MAIN) {
                let cls_s = if cls_span.is_empty() { "" } else { doc.span_str(cls_span) };
                let id_s = if id_span.is_empty() { "" } else { doc.span_str(id_span) };
                let is_explicit_comment = semantic_comment
                    || standardize::is_explicit_comment_or_sidebar(cls_s, id_s);
                let is_clutter = is_explicit_comment
                    || is_post_preview
                    || (tag != Atom::ARTICLE
                        && ((!cls_s.is_empty() && standardize::str_matches_clutter_partial(cls_s))
                            || (!id_s.is_empty()
                                && (standardize::str_matches_clutter_partial(id_s)
                                    || standardize::is_clutter_exact_id(id_s)))));
                if is_clutter && !has_real_main_or_article(doc, id) {
                    let total = *root_text_len.get_or_insert_with(|| doc.visible_text_len(root));
                    let sub_len = doc.visible_text_len(id);
                    let ok_to_drop = if is_explicit_comment {
                        total == 0 || total.saturating_sub(sub_len) >= 200
                    } else {
                        total == 0 || sub_len * 2 < total
                    };
                    if ok_to_drop {
                        root_text_len = Some(total.saturating_sub(sub_len));
                        let next = doc.next_after_subtree(id, root);
                        doc.decompose(id);
                        removed = true;
                        cur = next;
                        continue;
                    }
                }
            }

            // Fused standardization: code line-number gutters & copy buttons
            if !cls_span.is_empty()
                && matches!(tag, Atom::SPAN | Atom::DIV | Atom::TD | Atom::TH | Atom::ASIDE)
            {
                let cls_s = doc.span_str(cls_span);
                if standardize::is_code_gutter_cls(doc, id, cls_s)
                    || standardize::is_copy_ui_cls(doc, id, cls_s)
                {
                    let next = doc.next_after_subtree(id, root);
                    doc.decompose(id);
                    removed = true;
                    cur = next;
                    continue;
                }
            }

            // Fused standardization + URL cleanup for <a>
            if href_idx != NO_ATTR {
                let href = doc.span_str(doc.attrs[href_idx as usize].val).trim();
                if href.starts_with('#') {
                    if standardize::is_heading_anchor_to_drop(doc, id, doc.span_str(cls_span)) {
                        let next = doc.next_after_subtree(id, root);
                        doc.decompose(id);
                        removed = true;
                        cur = next;
                        continue;
                    }
                    doc.remove_attr(id, "href");
                } else if href.is_empty() || url::has_unsafe_scheme(href) {
                    doc.remove_attr(id, "href");
                } else if !url::is_http_url(href) || href.contains("/.") {
                    doc.resolve_attr_entry_url(href_idx, base);
                }
            }

            // Fused standardization + URL cleanup for <img>
            if tag == Atom::IMG {
                let needs_upgrade = if src_idx == NO_ATTR {
                    true
                } else {
                    let s = doc.span_str(doc.attrs[src_idx as usize].val).trim();
                    s.is_empty()
                        || url::is_data_url(s)
                        || ascii_contains_ignore_case(s, "placeholder")
                        || ascii_contains_ignore_case(s, "spacer.gif")
                };
                if needs_upgrade {
                    standardize::upgrade_lazy_img(doc, id, base);
                    if let Some(raw_src) = doc.attr_atom(id, Atom::SRC) {
                        let src = raw_src.trim();
                        if src.is_empty() || url::is_data_url(src) {
                            if !src.is_empty() {
                                doc.set_attr(id, "src", "");
                            }
                        } else if !url::is_http_url(src) || src.contains("/.") {
                            doc.resolve_attr_url(id, "src", base);
                        }
                    }
                } else {
                    let src = doc.span_str(doc.attrs[src_idx as usize].val).trim();
                    if !url::is_http_url(src) || src.contains("/.") {
                        doc.resolve_attr_entry_url(src_idx, base);
                    }
                }
                cur = doc.next_after_subtree(id, root);
                continue;
            }

            // Fused standardization: GitHub / Obsidian / Docusaurus / MkDocs callouts
            if (!callout_span.is_empty() || !cls_span.is_empty())
                && matches!(tag, Atom::DIV | Atom::ASIDE | Atom::BLOCKQUOTE)
                && let Some(kind) = standardize::detect_callout_from_attrs(
                    doc.span_str(callout_span),
                    doc.span_str(cls_span),
                )
            {
                doc.set_attr(id, "data-warkdown-callout", kind);
                doc.has_callout = true;
            }
        } else if tag == Atom::IMG {
            standardize::upgrade_lazy_img(doc, id, base);
            cur = doc.next_after_subtree(id, root);
            continue;
        }

        if tag == Atom::PRE {
            standardize::normalize_pre_code(doc, id);
        } else if tag == Atom::TABLE && doc.has_table {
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
        let (own, has_header_or_caption, has_nested_table) = own_table_nodes(doc, table);
        let is_presentation = doc.attr_atom(table, Atom::ROLE) == Some("presentation")
            || doc.attr_atom(table, Atom::BORDER).map(|b| b.trim() == "0").unwrap_or(false);
        let is_layout = if !has_header_or_caption && is_presentation && has_nested_table {
            true
        } else if has_header_or_caption {
            own.iter().all(|&r| {
                if doc.tag_atom(r) != Some(Atom::TR) {
                    return true;
                }
                let mut cells = 0usize;
                let mut ch = doc.nodes[r].first_child();
                while let Some(c) = ch {
                    if doc.is_live(c) && matches!(doc.tag_atom(c), Some(Atom::TD | Atom::TH)) {
                        cells += 1;
                        if cells > 1 {
                            return false;
                        }
                    }
                    ch = doc.nodes[c].next_sibling();
                }
                true
            })
        } else {
            own.iter().all(|&r| {
                if doc.tag_atom(r) != Some(Atom::TR) {
                    return true;
                }
                let mut nonempty_cells = 0usize;
                let mut ch = doc.nodes[r].first_child();
                while let Some(c) = ch {
                    if doc.is_live(c) && matches!(doc.tag_atom(c), Some(Atom::TD | Atom::TH))
                        && doc.has_non_whitespace_text(c)
                    {
                        nonempty_cells += 1;
                        if nonempty_cells > 1 {
                            return false;
                        }
                    }
                    ch = doc.nodes[c].next_sibling();
                }
                true
            })
        };

        if is_layout {
            for &c in &own {
                if !doc.is_live(c) {
                    continue;
                }
                if matches!(doc.tag_atom(c), Some(Atom::TD | Atom::TH)) {
                    doc.rename_atom(c, Atom::DIV);
                } else {
                    doc.unwrap_node(c);
                }
            }
            doc.rename_atom(table, Atom::DIV);
        }
    }
    removed
}
