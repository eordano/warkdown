//! `warkdown`: Zero-dependency HTML parser, Mozilla Readability article extractor,
//! and Markdown converter that compiles to native CLI, core `wasm32-unknown-unknown`,
//! and WebAssembly Component Model (WIT) modules.

#![deny(unsafe_code)]

pub mod clean;
#[cfg(not(target_arch = "wasm32"))]
pub mod cli;
pub mod dom;
pub mod encoding;
#[cfg(not(target_arch = "wasm32"))]
pub mod fetch;
pub mod html;
#[cfg(not(target_arch = "wasm32"))]
pub mod http_native;
pub mod inflate;
pub mod json;
pub mod markdown;
pub mod page;
pub mod readability;
pub mod standardize;
pub mod url;
#[cfg(target_arch = "wasm32")]
mod wit_abi;

pub use crate::dom::LimitHits;
pub use crate::html::ParseLimits;
use crate::readability::ReadabilityOptions;

/// High-level helper: convert HTML string to clean Markdown using default limits.
pub fn html_to_markdown(
    html_str: &str,
    base_url: &str,
    use_readability: bool,
    strip_chrome: bool,
    add_title_heading: bool,
) -> String {
    html_to_markdown_with_limits(
        html_str,
        base_url,
        use_readability,
        strip_chrome,
        add_title_heading,
        html::ParseLimits::default(),
        markdown::DEFAULT_MAX_MD_DEPTH,
    )
    .0
}

/// High-level helper: convert HTML string to clean Markdown with runtime-configurable limits,
/// returning `(markdown, limits_hit)`.
pub fn html_to_markdown_with_limits(
    html_str: &str,
    base_url: &str,
    use_readability: bool,
    strip_chrome: bool,
    add_title_heading: bool,
    parse_limits: html::ParseLimits,
    max_md_depth: usize,
) -> (String, dom::LimitHits) {
    let (mut body, title, _rendition, mut hits) = if strip_chrome {
        page::html_body_with_limits(html_str, base_url, use_readability, parse_limits, max_md_depth)
    } else {
        let mut doc = html::parse_with_limits(html_str, parse_limits);
        let mut h = doc.limits_hit;
        let resolved_base = clean::resolve_base_url(&doc, base_url);
        let title = clean::page_title(&doc);
        clean::clean(&mut doc, &resolved_base, false);
        let root = doc.find_html_body().unwrap_or(doc.root);
        let (md, md_hit) = markdown::convert_with_report(&doc, root, max_md_depth);
        h.max_md_depth |= md_hit;
        (md, title, "page".to_string(), h)
    };
    body = markdown::tidy(&body);
    if add_title_heading && !title.is_empty() {
        let first = body.split('\n').next().unwrap_or("");
        let matches = first
            .strip_prefix('#')
            .map(|r| r.starts_with(char::is_whitespace) && r.trim() == title)
            .unwrap_or(false);
        if !matches {
            body = format!("# {title}\n\n{body}");
        }
    }
    let _ = &mut hits;
    (body, hits)
}

/// High-level helper: extract readable article from HTML.
pub fn extract_readability(
    html_str: &str,
    base_url: &str,
    keep_classes: bool,
) -> Option<readability::Article> {
    extract_readability_with_limits(html_str, base_url, keep_classes, html::ParseLimits::default()).0
}

/// High-level helper: extract readable article from HTML with custom `ParseLimits`.
pub fn extract_readability_with_limits(
    html_str: &str,
    base_url: &str,
    keep_classes: bool,
    parse_limits: html::ParseLimits,
) -> (Option<readability::Article>, dom::LimitHits) {
    let opts = ReadabilityOptions {
        base_url: base_url.to_string(),
        keep_classes,
        char_threshold: 500,
        keep_low_confidence: true,
        check_readerable: false,
        parse_limits,
    };
    readability::extract_with_report(html_str, &opts)
}

#[cfg(target_arch = "wasm32")]
#[allow(unsafe_code)]
mod wasm_abi {
    use super::*;
    use crate::page::{PageInput, RenderOptions};
    use std::alloc::{alloc, dealloc, handle_alloc_error, Layout};
    use std::cell::RefCell;

    const MAX_WASM_ALLOC: usize = 640 * 1024 * 1024;
    const RESULT_RETAIN_CAP: usize = 2_560 * 1024;

    thread_local! {
        static RESULT_BUF: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }

    fn store_result(bytes: Vec<u8>) -> usize {
        let len = bytes.len();
        RESULT_BUF.with(|buf| {
            *buf.borrow_mut() = bytes;
        });
        len
    }

    unsafe fn slice_from_raw<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
        if ptr.is_null() || len == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(ptr, len) }
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn warkdown_alloc(len: usize) -> *mut u8 {
        if len == 0 {
            return std::ptr::null_mut();
        }
        if len > MAX_WASM_ALLOC {
            std::process::abort();
        }
        let Ok(layout) = Layout::from_size_align(len, 1) else {
            std::process::abort();
        };
        let ptr = unsafe { alloc(layout) };
        if ptr.is_null() {
            handle_alloc_error(layout);
        }
        ptr
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn warkdown_dealloc(ptr: *mut u8, len: usize) {
        if !ptr.is_null() && len > 0 {
            if let Ok(layout) = Layout::from_size_align(len, 1) {
                unsafe { dealloc(ptr, layout) };
            }
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn warkdown_result_ptr() -> *const u8 {
        RESULT_BUF.with(|buf| buf.borrow().as_ptr())
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn warkdown_result_len() -> usize {
        RESULT_BUF.with(|buf| buf.borrow().len())
    }

    /// Release the retained result buffer if oversized, preventing linear-memory growth in long-lived hosts.
    #[unsafe(no_mangle)]
    pub extern "C" fn warkdown_result_clear() {
        RESULT_BUF.with(|buf| {
            let mut b = buf.borrow_mut();
            b.clear();
            if b.capacity() > RESULT_RETAIN_CAP {
                b.shrink_to(0);
            }
        });
    }

    /// Convert HTML bytes to Markdown.
    /// `flags`: bit 0 = use_readability, bit 1 = strip_chrome, bit 2 = add_title_heading.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn warkdown_html_to_markdown(
        html_ptr: *const u8,
        html_len: usize,
        base_ptr: *const u8,
        base_len: usize,
        flags: u32,
    ) -> usize {
        let html_bytes = unsafe { slice_from_raw(html_ptr, html_len) };
        let base_bytes = unsafe { slice_from_raw(base_ptr, base_len) };
        let html_str = encoding::decode(html_bytes, "", true);
        let base_str = std::str::from_utf8(base_bytes).unwrap_or("");
        let use_readability = (flags & 1) != 0;
        let strip_chrome = (flags & 2) != 0;
        let add_title = (flags & 4) != 0;
        let md = html_to_markdown(&html_str, base_str, use_readability, strip_chrome, add_title);
        store_result(md.into_bytes())
    }

    /// Extract Readability article as JSON (matching `readability-cli --json`).
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn warkdown_readability_json(
        html_ptr: *const u8,
        html_len: usize,
        base_ptr: *const u8,
        base_len: usize,
        keep_classes: u32,
    ) -> usize {
        let html_bytes = unsafe { slice_from_raw(html_ptr, html_len) };
        let base_bytes = unsafe { slice_from_raw(base_ptr, base_len) };
        let html_str = encoding::decode(html_bytes, "", true);
        let base_str = std::str::from_utf8(base_bytes).unwrap_or("");
        let out = match extract_readability(&html_str, base_str, keep_classes != 0) {
            Some(article) => article.to_json_value().to_compact_string(),
            None => "null".to_string(),
        };
        store_result(out.into_bytes())
    }

    /// Extract Readability article as standalone HTML document.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn warkdown_readability_html(
        html_ptr: *const u8,
        html_len: usize,
        base_ptr: *const u8,
        base_len: usize,
        keep_classes: u32,
    ) -> usize {
        let html_bytes = unsafe { slice_from_raw(html_ptr, html_len) };
        let base_bytes = unsafe { slice_from_raw(base_ptr, base_len) };
        let html_str = encoding::decode(html_bytes, "", true);
        let base_str = std::str::from_utf8(base_bytes).unwrap_or("");
        let out = match extract_readability(&html_str, base_str, keep_classes != 0) {
            Some(article) => article.to_standalone_html(),
            None => String::new(),
        };
        store_result(out.into_bytes())
    }

    fn json_usize_any(obj: &json::JsonValue, keys: &[&str]) -> Option<usize> {
        for &k in keys {
            if let Some(n) = obj.get(k).and_then(|v| v.as_u64()) {
                return Some(n as usize);
            }
        }
        None
    }

    fn parse_limits_from_json(obj: &json::JsonValue) -> (html::ParseLimits, usize) {
        let mut limits = html::ParseLimits::default();
        if let Some(n) = json_usize_any(obj, &["max_nodes", "maxNodes"]) {
            limits.max_nodes = n;
        }
        if let Some(n) = json_usize_any(obj, &["max_depth", "maxDepth", "max_open_depth", "maxOpenDepth"]) {
            limits.max_open_depth = n;
        }
        if let Some(n) = json_usize_any(obj, &["max_attrs", "maxAttrs", "max_attrs_per_element", "maxAttrsPerElement"]) {
            limits.max_attrs_per_element = n;
        }
        let max_md_depth = json_usize_any(obj, &["max_md_depth", "maxMdDepth"])
            .unwrap_or(markdown::DEFAULT_MAX_MD_DEPTH);
        (limits, max_md_depth)
    }

    /// Convert HTML bytes to Markdown using JSON options (supports runtime limits).
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn warkdown_html_to_markdown_json(
        html_ptr: *const u8,
        html_len: usize,
        opts_ptr: *const u8,
        opts_len: usize,
    ) -> usize {
        let html_bytes = unsafe { slice_from_raw(html_ptr, html_len) };
        let opts_raw =
            std::str::from_utf8(unsafe { slice_from_raw(opts_ptr, opts_len) }).unwrap_or("{}");
        let parsed = json::parse(opts_raw).unwrap_or(json::JsonValue::Object(vec![]));
        let html_str = encoding::decode(html_bytes, "", true);
        let base_str = parsed
            .get("baseUrl")
            .or_else(|| parsed.get("base_url"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let use_readability = parsed
            .get("readability")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let strip_chrome = parsed
            .get("stripChrome")
            .or_else(|| parsed.get("strip_chrome"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let add_title = parsed
            .get("addTitle")
            .or_else(|| parsed.get("add_title"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let (parse_limits, max_md_depth) = parse_limits_from_json(&parsed);
        let (md, _) = html_to_markdown_with_limits(
            &html_str,
            base_str,
            use_readability,
            strip_chrome,
            add_title,
            parse_limits,
            max_md_depth,
        );
        store_result(md.into_bytes())
    }

    /// Extract Readability article using JSON options (supports runtime limits; `as_html` selects HTML vs JSON output).
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn warkdown_readability_opts_json(
        html_ptr: *const u8,
        html_len: usize,
        opts_ptr: *const u8,
        opts_len: usize,
        as_html: u32,
    ) -> usize {
        let html_bytes = unsafe { slice_from_raw(html_ptr, html_len) };
        let opts_raw =
            std::str::from_utf8(unsafe { slice_from_raw(opts_ptr, opts_len) }).unwrap_or("{}");
        let parsed = json::parse(opts_raw).unwrap_or(json::JsonValue::Object(vec![]));
        let html_str = encoding::decode(html_bytes, "", true);
        let base_str = parsed
            .get("baseUrl")
            .or_else(|| parsed.get("base_url"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let keep_classes = parsed
            .get("keepClasses")
            .or_else(|| parsed.get("keep_classes"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let (parse_limits, _) = parse_limits_from_json(&parsed);
        let (art, _) = extract_readability_with_limits(&html_str, base_str, keep_classes, parse_limits);
        let out = match (as_html != 0, art) {
            (true, Some(article)) => article.to_standalone_html(),
            (true, None) => String::new(),
            (false, Some(article)) => article.to_json_value().to_compact_string(),
            (false, None) => "null".to_string(),
        };
        store_result(out.into_bytes())
    }

    /// Run full `page-markdown` render pipeline from raw response bytes + JSON options.
    /// Returns JSON `{"markdown": "...", "meta": {...}}`.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn warkdown_render_page_json(
        body_ptr: *const u8,
        body_len: usize,
        opts_ptr: *const u8,
        opts_len: usize,
    ) -> usize {
        let body = unsafe { slice_from_raw(body_ptr, body_len) }.to_vec();
        let opts_raw =
            std::str::from_utf8(unsafe { slice_from_raw(opts_ptr, opts_len) }).unwrap_or("{}");
        let parsed = json::parse(opts_raw).unwrap_or(json::JsonValue::Object(vec![]));

        let url_str = parsed
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or("https://example.com/")
            .to_string();
        let final_url = parsed
            .get("final_url")
            .and_then(|v| v.as_str())
            .unwrap_or(&url_str)
            .to_string();
        let status = parsed
            .get("status")
            .and_then(|v| v.as_u64())
            .unwrap_or(200) as u16;
        let content_type = parsed
            .get("content_type")
            .and_then(|v| v.as_str())
            .unwrap_or("text/html; charset=utf-8")
            .to_string();
        let clipped = parsed
            .get("clipped")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let page_input = PageInput {
            url: url_str,
            final_url,
            status,
            content_type,
            body,
            clipped,
        };
        let (parse_limits, max_md_depth) = parse_limits_from_json(&parsed);
        let render_opts = RenderOptions {
            archive_url: parsed
                .get("archive_url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            fetched_at: parsed
                .get("fetched_at")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            max_bytes: json_usize_any(&parsed, &["max_bytes", "maxBytes"])
                .unwrap_or(page::DEFAULT_MAX_BYTES),
            use_readability: parsed
                .get("readability")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
            parse_limits,
            max_md_depth,
        };

        let (md, meta) = page::render(&page_input, &render_opts);
        let resp = json::JsonValue::Object(vec![
            ("markdown".to_string(), json::JsonValue::String(md)),
            ("meta".to_string(), meta.to_json_value()),
        ]);
        store_result(resp.to_compact_string().into_bytes())
    }
}
