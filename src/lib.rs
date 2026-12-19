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

use crate::readability::ReadabilityOptions;

/// High-level helper: convert HTML string to clean Markdown.
pub fn html_to_markdown(
    html_str: &str,
    base_url: &str,
    use_readability: bool,
    strip_chrome: bool,
    add_title_heading: bool,
) -> String {
    let (mut body, title, _rendition) = if strip_chrome {
        page::html_body(html_str, base_url, use_readability)
    } else {
        let mut doc = html::parse(html_str);
        let title = clean::page_title(&doc);
        clean::clean(&mut doc, base_url, false);
        let root = doc.find_first_tag(doc.root, "body").unwrap_or(doc.root);
        (markdown::convert(&doc, root), title, "page".to_string())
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
    body
}

/// High-level helper: extract readable article from HTML.
pub fn extract_readability(
    html_str: &str,
    base_url: &str,
    keep_classes: bool,
) -> Option<readability::Article> {
    let opts = ReadabilityOptions {
        base_url: base_url.to_string(),
        keep_classes,
        char_threshold: 500,
        keep_low_confidence: true,
        check_readerable: false,
    };
    readability::extract(html_str, &opts)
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
            max_bytes: parsed
                .get("max_bytes")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize)
                .unwrap_or(page::DEFAULT_MAX_BYTES),
            use_readability: parsed
                .get("readability")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
        };

        let (md, meta) = page::render(&page_input, &render_opts);
        let resp = json::JsonValue::Object(vec![
            ("markdown".to_string(), json::JsonValue::String(md)),
            ("meta".to_string(), meta.to_json_value()),
        ]);
        store_result(resp.to_compact_string().into_bytes())
    }
}
