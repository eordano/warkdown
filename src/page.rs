//! Full `page-markdown` rendering pipeline (content classification, readability vs main/page
//! selection, JSON/markdown/code/binary handling, YAML front matter, and byte bounding).

use crate::clean;
use crate::dom::{collapse_whitespace, Atom};
use crate::encoding;
use crate::html;
use crate::json::{self, JsonValue};
use crate::markdown;
use crate::readability::{self, ReadabilityOptions};
use crate::url;

pub const DEFAULT_MAX_BYTES: usize = 2_560 * 1024;
pub const HEADROOM: usize = 2048;

const TEXT_TYPES: &[&str] = &[
    "application/javascript",
    "application/x-javascript",
    "application/ecmascript",
    "application/xml",
    "application/x-yaml",
    "application/yaml",
    "application/toml",
    "application/x-sh",
    "application/sql",
    "application/x-httpd-php",
];

const PROSE_EXTENSIONS: &[&str] = &["", "txt", "text", "rst", "adoc", "log", "org"];
const MARKDOWN_EXTENSIONS: &[&str] = &["md", "markdown", "mdx"];

pub fn language_for_ext(ext: &str) -> String {
    match ext {
        "py" => "python",
        "rs" => "rust",
        "js" | "mjs" => "javascript",
        "ts" => "typescript",
        "tsx" => "tsx",
        "jsx" => "jsx",
        "sh" | "bash" => "bash",
        "nix" => "nix",
        "go" => "go",
        "rb" => "ruby",
        "c" | "h" => "c",
        "cc" | "cpp" | "hpp" => "cpp",
        "java" => "java",
        "kt" => "kotlin",
        "swift" => "swift",
        "cs" => "csharp",
        "php" => "php",
        "lua" => "lua",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "json" => "json",
        "xml" => "xml",
        "html" => "html",
        "css" => "css",
        "sql" => "sql",
        "diff" | "patch" => "diff",
        "ex" | "exs" => "elixir",
        "hs" => "haskell",
        "ml" => "ocaml",
        "zig" => "zig",
        "dockerfile" => "dockerfile",
        "proto" => "protobuf",
        "csv" => "csv",
        other => {
            if !other.is_empty() && other.chars().all(|c| c.is_ascii_alphanumeric()) {
                return other.to_string();
            }
            return String::new();
        }
    }
    .to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentKind {
    Html,
    Json,
    Markdown,
    Text,
    Binary,
}

impl ContentKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ContentKind::Html => "html",
            ContentKind::Json => "json",
            ContentKind::Markdown => "markdown",
            ContentKind::Text => "text",
            ContentKind::Binary => "binary",
        }
    }

    pub fn source_ext(&self) -> &'static str {
        match self {
            ContentKind::Html => "html",
            ContentKind::Json => "json",
            ContentKind::Markdown => "md",
            ContentKind::Text => "txt",
            ContentKind::Binary => "bin",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PageInput {
    pub url: String,
    pub final_url: String,
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
    pub clipped: bool,
}

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub archive_url: String,
    pub fetched_at: String,
    pub max_bytes: usize,
    pub use_readability: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            archive_url: String::new(),
            fetched_at: String::new(),
            max_bytes: DEFAULT_MAX_BYTES,
            use_readability: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PageMeta {
    pub title: String,
    pub source: String,
    pub final_url: String,
    pub fetched_at: String,
    pub http_status: u16,
    pub content_type: String,
    pub archive: String,
    pub rendition: String,
    pub truncated: bool,
    pub source_clipped: bool,
    pub kind: ContentKind,
    pub bytes: usize,
    pub raw_bytes: usize,
    pub estimated_tokens: usize,
}

/// Fast zero-dep LLM token count estimate (matching ~4 chars/token heuristic).
pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let by_bytes = text.len().div_ceil(4);
    let words = if text.is_ascii() {
        let mut count = 0usize;
        let mut in_word = false;
        for &b in text.as_bytes() {
            if b > b' ' || !b.is_ascii_whitespace() {
                if !in_word {
                    count += 1;
                    in_word = true;
                }
            } else {
                in_word = false;
            }
        }
        count
    } else {
        text.split_whitespace().count()
    };
    by_bytes.max(words)
}

impl PageMeta {
    pub fn to_json_value(&self) -> JsonValue {
        JsonValue::Object(vec![
            ("title".to_string(), JsonValue::String(self.title.clone())),
            ("source".to_string(), JsonValue::String(self.source.clone())),
            (
                "final_url".to_string(),
                JsonValue::String(self.final_url.clone()),
            ),
            (
                "fetched_at".to_string(),
                JsonValue::String(self.fetched_at.clone()),
            ),
            (
                "http_status".to_string(),
                JsonValue::Number(self.http_status.to_string()),
            ),
            (
                "content_type".to_string(),
                JsonValue::String(self.content_type.clone()),
            ),
            (
                "archive".to_string(),
                JsonValue::String(self.archive.clone()),
            ),
            (
                "rendition".to_string(),
                JsonValue::String(self.rendition.clone()),
            ),
            ("truncated".to_string(), JsonValue::Bool(self.truncated)),
            (
                "source_clipped".to_string(),
                JsonValue::Bool(self.source_clipped),
            ),
            (
                "kind".to_string(),
                JsonValue::String(self.kind.as_str().to_string()),
            ),
            ("bytes".to_string(), JsonValue::Number(self.bytes.to_string())),
            (
                "raw_bytes".to_string(),
                JsonValue::Number(self.raw_bytes.to_string()),
            ),
            (
                "estimated_tokens".to_string(),
                JsonValue::Number(self.estimated_tokens.to_string()),
            ),
        ])
    }
}

/// Classify a fetched HTTP body into html, json, markdown, text, or binary.
pub fn classify(content_type: &str, url_str: &str, body: &[u8]) -> ContentKind {
    let ct = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let ext = url::path_extension(url_str);

    if ct == "text/html" || ct == "application/xhtml+xml" {
        return ContentKind::Html;
    }
    if ct == "application/json" || ct.ends_with("+json") {
        return ContentKind::Json;
    }
    if ct == "text/markdown" || ct == "text/x-markdown" {
        return ContentKind::Markdown;
    }
    if ct.starts_with("text/") || TEXT_TYPES.contains(&ct.as_str()) {
        return if MARKDOWN_EXTENSIONS.contains(&ext.as_str()) {
            ContentKind::Markdown
        } else {
            ContentKind::Text
        };
    }
    if ct.is_empty() || ct == "application/octet-stream" {
        let head_len = body.len().min(1024);
        let head_str = String::from_utf8_lossy(&body[..head_len]);
        let head_trimmed = head_str.trim_start().to_ascii_lowercase();
        if head_trimmed.starts_with("<!doctype html") || head_trimmed.contains("<html") {
            return ContentKind::Html;
        }
        if let Ok(s) = std::str::from_utf8(body) {
            if json::parse(s).is_ok() {
                return ContentKind::Json;
            }
            let check_len = body.len().min(8192);
            if !body[..check_len].contains(&0) {
                return if MARKDOWN_EXTENSIONS.contains(&ext.as_str()) {
                    ContentKind::Markdown
                } else {
                    ContentKind::Text
                };
            }
        }
    }
    ContentKind::Binary
}

/// Render HTML to `(markdown_body, title, rendition_name)` with single-pass DOM parsing
/// (zero redundant HTML serialization/re-parsing or DOM cloning when built-in readability wins).
pub fn html_body(html_str: &str, base: &str, use_readability: bool) -> (String, String, String) {
    let mut doc = html::parse(html_str);
    let mut resolved_base = base.to_string();
    if doc.has_base
        && let Some(base_el) = doc.find_first_atom(doc.root, Atom::BASE)
        && let Some(href) = doc.attr_atom(base_el, Atom::HREF)
    {
        let trimmed = href.trim();
        if !trimmed.is_empty() {
            resolved_base = url::resolve(&resolved_base, trimmed);
        }
    }

    let title = clean::page_title(&doc);

    // Run Readability by moving `doc` directly into Pass 1 (zero Document::clone() on the
    // common path!). Only re-parse `html_str` in the rare fallback case where Readability
    // returns empty or keeps < 50% of the uncleaned reference text.
    if use_readability && readability::is_probably_readerable(&doc) {
        let raw_main = doc
            .find_first_atom(doc.root, Atom::MAIN)
            .or_else(|| doc.find_first_by_attr(doc.root, "role", "main"));
        let raw_ref = raw_main
            .filter(|&m| doc.has_non_whitespace_text(m))
            .or_else(|| doc.find_first_atom(doc.root, Atom::BODY))
            .unwrap_or(doc.root);
        let raw_ref_len = doc.normalized_text_len(raw_ref);

        let ropts = ReadabilityOptions {
            base_url: resolved_base.clone(),
            keep_classes: true,
            char_threshold: 500,
            keep_low_confidence: true,
            check_readerable: false,
        };
        if let Some((mut art_doc, art_root, art_title, rd_len)) =
            readability::extract_article_doc_owned(doc, html_str, &ropts)
        {
            let removed = clean::clean_root(&mut art_doc, art_root, &resolved_base, false);
            let art_len = if removed {
                art_doc.normalized_text_len(art_root)
            } else {
                rd_len
            };
            if art_len > 0 {
                if (art_len as f64) >= 0.5 * (raw_ref_len as f64) {
                    let md = markdown::convert(&art_doc, art_root);
                    let chosen_title = if !art_title.is_empty() {
                        art_title
                    } else {
                        title
                    };
                    return (md, chosen_title, "readability".to_string());
                }

                let mut fallback = html::parse(html_str);
                clean::clean(&mut fallback, &resolved_base, true);
                let main = fallback
                    .find_first_atom(fallback.root, Atom::MAIN)
                    .or_else(|| fallback.find_first_by_attr(fallback.root, "role", "main"));
                let body_el = fallback.find_first_atom(fallback.root, Atom::BODY);
                let use_main = main
                    .map(|m| fallback.has_non_whitespace_text(m))
                    .unwrap_or(false);
                let reference = if use_main {
                    main.unwrap()
                } else {
                    body_el.unwrap_or(fallback.root)
                };
                let reference_len = fallback.normalized_text_len(reference);
                if (art_len as f64) >= 0.5 * (reference_len as f64) {
                    let md = markdown::convert(&art_doc, art_root);
                    let chosen_title = if !art_title.is_empty() {
                        art_title
                    } else {
                        title
                    };
                    return (md, chosen_title, "readability".to_string());
                }
                let md = markdown::convert(&fallback, reference);
                let rendition = if use_main { "main" } else { "page" };
                return (md, title, rendition.to_string());
            }
        }
        doc = html::parse(html_str);
    }

    clean::clean(&mut doc, &resolved_base, true);
    let main = doc
        .find_first_atom(doc.root, Atom::MAIN)
        .or_else(|| doc.find_first_by_attr(doc.root, "role", "main"));
    let body_el = doc.find_first_atom(doc.root, Atom::BODY);
    let use_main = main
        .map(|m| doc.normalized_text_len(m) > 0)
        .unwrap_or(false);
    let reference = if use_main {
        main.unwrap()
    } else {
        body_el.unwrap_or(doc.root)
    };

    let md = markdown::convert(&doc, reference);
    let rendition = if use_main { "main" } else { "page" };
    (md, title, rendition.to_string())
}

/// Render HTML using a pluggable readability extractor (handy for tests and custom overrides).
pub fn html_body_with_extractor<F>(
    html_str: &str,
    base: &str,
    readable: F,
) -> (String, String, String)
where
    F: FnOnce(&str, &str) -> Option<(String, String)>,
{
    let mut doc = html::parse(html_str);
    let mut resolved_base = base.to_string();
    if let Some(base_el) = doc.find_first_tag(doc.root, "base")
        && let Some(href) = doc.attr(base_el, "href") {
            let trimmed = href.trim();
            if !trimmed.is_empty() {
                resolved_base = url::resolve(&resolved_base, trimmed);
            }
        }

    let title = clean::page_title(&doc);
    clean::clean(&mut doc, &resolved_base, true);

    let main = doc
        .find_first_tag(doc.root, "main")
        .or_else(|| doc.find_first_by_attr(doc.root, "role", "main"));
    let body_el = doc.find_first_tag(doc.root, "body");
    let use_main = main
        .map(|m| doc.normalized_text_len(m) > 0)
        .unwrap_or(false);
    let reference = if use_main {
        main.unwrap()
    } else {
        body_el.unwrap_or(doc.root)
    };
    let reference_len = doc.normalized_text_len(reference);

    if let Some((art_title, art_html)) = readable(html_str, &resolved_base)
        && !art_html.is_empty() {
            let mut art_doc = html::parse(&art_html);
            clean::clean(&mut art_doc, &resolved_base, false);
            let art_len = art_doc.normalized_text_len(art_doc.root);
            if art_len > 0 && (art_len as f64) >= 0.5 * (reference_len as f64) {
                let md = markdown::convert(&art_doc, art_doc.root);
                let chosen_title = if !art_title.is_empty() {
                    art_title
                } else {
                    title
                };
                return (md, chosen_title, "readability".to_string());
            }
        }

    let md = markdown::convert(&doc, reference);
    let rendition = if use_main { "main" } else { "page" };
    (md, title, rendition.to_string())
}

pub fn front_matter(meta: &PageMeta) -> String {
    fn push_str(out: &mut String, key: &str, val: &str) {
        if !val.is_empty() {
            out.push_str(key);
            out.push_str(": ");
            json::write_json_string(out, val);
            out.push('\n');
        }
    }
    let mut out = String::with_capacity(512);
    out.push_str("---\n");
    push_str(&mut out, "title", &meta.title);
    push_str(&mut out, "source", &meta.source);
    push_str(&mut out, "final_url", &meta.final_url);
    push_str(&mut out, "fetched_at", &meta.fetched_at);
    if meta.http_status > 0 {
        use std::fmt::Write;
        let _ = writeln!(out, "http_status: {}", meta.http_status);
    }
    push_str(&mut out, "content_type", &meta.content_type);
    push_str(&mut out, "archive", &meta.archive);
    push_str(&mut out, "rendition", &meta.rendition);
    out.push_str("truncated: ");
    out.push_str(if meta.truncated { "true\n" } else { "false\n" });
    out.push_str("---\n\n");
    out
}

fn contains_script_tag(html_str: &str) -> bool {
    let bytes = html_str.as_bytes();
    if bytes.len() < 7 {
        return false;
    }
    for i in 0..=bytes.len() - 7 {
        if bytes[i] == b'<' && bytes[i + 1..i + 7].eq_ignore_ascii_case(b"script") {
            return true;
        }
    }
    false
}

fn first_line_matches_h1_title(body: &str, title: &str) -> bool {
    let first_line = body.split('\n').next().unwrap_or("");
    let Some(rest) = first_line.strip_prefix('#') else {
        return false;
    };
    if !rest.starts_with(char::is_whitespace) {
        return false;
    }
    let h1 = rest.trim();
    if h1.eq_ignore_ascii_case(title) {
        return true;
    }
    if !h1.is_empty() {
        for sep in [" | ", " - ", " — ", " – ", " :: ", " » "] {
            for idx in [title.find(sep), title.rfind(sep)].into_iter().flatten() {
                let prefix = title[..idx].trim();
                let suffix = title[idx + sep.len()..].trim();
                if h1.eq_ignore_ascii_case(prefix) || h1.eq_ignore_ascii_case(suffix) {
                    return true;
                }
            }
        }
    }
    false
}

/// Full render pipeline using the single-parse fast path.
pub fn render(page: &PageInput, opts: &RenderOptions) -> (String, PageMeta) {
    render_internal(page, opts, None::<fn(&str, &str) -> Option<(String, String)>>, None::<fn(&str) -> Option<String>>)
}

/// Full render pipeline using the single-parse fast path plus an optional headless-browser rerender hook.
pub fn render_with_browser<FB>(
    page: &PageInput,
    opts: &RenderOptions,
    rerender: Option<FB>,
) -> (String, PageMeta)
where
    FB: FnOnce(&str) -> Option<String>,
{
    render_internal(page, opts, None::<fn(&str, &str) -> Option<(String, String)>>, rerender)
}

/// Full render pipeline with pluggable readability and browser-rerender hooks.
pub fn render_with_hooks<FR, FB>(
    page: &PageInput,
    opts: &RenderOptions,
    readable: FR,
    rerender: Option<FB>,
) -> (String, PageMeta)
where
    FR: Fn(&str, &str) -> Option<(String, String)>,
    FB: FnOnce(&str) -> Option<String>,
{
    render_internal(page, opts, Some(readable), rerender)
}

fn render_internal<FR, FB>(
    page: &PageInput,
    opts: &RenderOptions,
    readable_override: Option<FR>,
    rerender: Option<FB>,
) -> (String, PageMeta)
where
    FR: Fn(&str, &str) -> Option<(String, String)>,
    FB: FnOnce(&str) -> Option<String>,
{
    let final_url = if page.final_url.is_empty() {
        page.url.as_str()
    } else {
        page.final_url.as_str()
    };
    let kind = classify(&page.content_type, final_url, &page.body);
    let mut title = String::new();
    let (mut body, mut rendition) = match kind {
        ContentKind::Html => {
            let html_cow = encoding::decode_cow(&page.body, &page.content_type, true);
            let html_str: &str = &html_cow;
            let (mut b, mut t, mut r) = match &readable_override {
                Some(hook) => html_body_with_extractor(html_str, final_url, hook),
                None => html_body(html_str, final_url, opts.use_readability),
            };
            if let Some(rr) = rerender
                && b.trim().len() < 200 && contains_script_tag(html_str)
                    && let Some(dom) = rr(final_url) {
                        let (b2, t2, r2) = match &readable_override {
                            Some(hook) => html_body_with_extractor(&dom, final_url, hook),
                            None => html_body(&dom, final_url, opts.use_readability),
                        };
                        b = b2;
                        if !t2.is_empty() {
                            t = t2;
                        }
                        r = format!("{r2}+rendered");
                    }
            title = t;
            (b, r)
        }
        ContentKind::Json => {
            let text = encoding::decode_cow(&page.body, &page.content_type, false);
            let formatted = json::pretty_print(&text).unwrap_or_else(|| text.into_owned());
            (markdown::fence(&formatted, "json"), "json".to_string())
        }
        ContentKind::Markdown => (
            encoding::decode(&page.body, &page.content_type, false),
            "markdown".to_string(),
        ),
        ContentKind::Text => {
            let text = encoding::decode_cow(&page.body, &page.content_type, false);
            let ext = url::path_extension(final_url);
            if PROSE_EXTENSIONS.contains(&ext.as_str()) {
                (text.into_owned(), "text".to_string())
            } else {
                let lang = language_for_ext(&ext);
                (markdown::fence(&text, &lang), "code".to_string())
            }
        }
        ContentKind::Binary => {
            let ct = page
                .content_type
                .split(';')
                .next()
                .unwrap_or("")
                .trim();
            let ct_display = if ct.is_empty() { "unknown" } else { ct };
            let plus = if page.clipped { "+" } else { "" };
            let desc = format!(
                "Binary content ({ct_display}, {} bytes{plus}) is not rendered as Markdown; the archive holds the file.",
                page.body.len()
            );
            (desc, "binary".to_string())
        }
    };

    body = markdown::tidy(&body);
    title = clean::truncate_chars(&collapse_whitespace(&title), 300);
    let prepend_h1 = !title.is_empty() && !first_line_matches_h1_title(&body, &title);
    let h1_prefix_len = if prepend_h1 { title.len() + 4 } else { 0 };

    let ct_clean = page
        .content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_string();

    let body_limit = opts.max_bytes.saturating_sub(HEADROOM);
    let (bounded_body, cut, needs_h1_prefix) = if h1_prefix_len + body.len() <= body_limit {
        (body, false, prepend_h1)
    } else if prepend_h1 {
        let mut with_h1 = String::with_capacity(h1_prefix_len + body.len());
        with_h1.push_str("# ");
        with_h1.push_str(&title);
        with_h1.push_str("\n\n");
        with_h1.push_str(&body);
        let (b, c) = markdown::bound(&with_h1, body_limit);
        (b, c, false)
    } else {
        let (b, c) = markdown::bound(&body, body_limit);
        (b, c, false)
    };

    let mut meta = PageMeta {
        title,
        source: page.url.clone(),
        final_url: if final_url != page.url {
            final_url.to_string()
        } else {
            String::new()
        },
        fetched_at: opts.fetched_at.clone(),
        http_status: page.status,
        content_type: ct_clean,
        archive: opts.archive_url.clone(),
        rendition: std::mem::take(&mut rendition),
        truncated: page.clipped || cut,
        source_clipped: page.clipped,
        kind,
        bytes: 0,
        raw_bytes: page.body.len(),
        estimated_tokens: 0,
    };

    let fm = front_matter(&meta);
    let body_start = fm.len();
    let mut markdown_out = String::with_capacity(
        fm.len() + if needs_h1_prefix { meta.title.len() + 4 } else { 0 } + bounded_body.len(),
    );
    markdown_out.push_str(&fm);
    if needs_h1_prefix {
        markdown_out.push_str("# ");
        markdown_out.push_str(&meta.title);
        markdown_out.push_str("\n\n");
    }
    markdown_out.push_str(&bounded_body);
    meta.bytes = markdown_out.len();
    meta.estimated_tokens = estimate_tokens(&markdown_out[body_start..]);
    (markdown_out, meta)
}
