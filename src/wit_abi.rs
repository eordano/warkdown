//! Zero-dependency WebAssembly Component Model Canonical ABI exports for `wit/warkdown.wit`
//! (`package warkdown:html@0.1.0`, `interface converter`).
//!
//! All input buffers transferred by the host via `cabi_realloc` are freed on drop,
//! and all returned buffers are freed by the corresponding `cabi_post_*` exports,
//! guaranteeing zero memory leaks across arbitrarily many host invocations.

#![cfg(target_arch = "wasm32")]
#![allow(unsafe_code)]

use std::alloc::{alloc, dealloc, handle_alloc_error, realloc, Layout};
use std::mem::MaybeUninit;

use crate::encoding;
use crate::page::{self, PageInput, RenderOptions};
use crate::readability::{self, ReadabilityOptions};

/// Guardrail against hostile allocations inside WASM linear memory (64 MiB).
const MAX_WASM_ALLOC: usize = 640 * 1024 * 1024;

const WORD: usize = std::mem::size_of::<usize>();

#[repr(align(4))]
struct RetArea([MaybeUninit<u8>; 26 * WORD]);

static mut RET_AREA: RetArea = RetArea([MaybeUninit::uninit(); 26 * WORD]);

/// Canonical ABI allocator required by WebAssembly Component Model hosts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cabi_realloc(
    old_ptr: *mut u8,
    old_size: usize,
    align: usize,
    new_size: usize,
) -> *mut u8 {
    let align = align.max(1);
    if new_size > MAX_WASM_ALLOC {
        std::process::abort();
    }
    if old_size == 0 {
        if new_size == 0 {
            return align as *mut u8;
        }
        let Ok(layout) = Layout::from_size_align(new_size, align) else {
            std::process::abort();
        };
        let ptr = unsafe { alloc(layout) };
        if ptr.is_null() {
            handle_alloc_error(layout);
        }
        ptr
    } else {
        let Ok(old_layout) = Layout::from_size_align(old_size, align) else {
            std::process::abort();
        };
        if new_size == 0 {
            unsafe { dealloc(old_ptr, old_layout) };
            return align as *mut u8;
        }
        let Ok(new_layout) = Layout::from_size_align(new_size, align) else {
            std::process::abort();
        };
        let ptr = unsafe { realloc(old_ptr, old_layout, new_size) };
        if ptr.is_null() {
            handle_alloc_error(new_layout);
        }
        ptr
    }
}

/// Take ownership of a host-allocated `list<u8>` buffer (`align = 1`) so it frees on drop.
unsafe fn lift_bytes(ptr: *mut u8, len: usize) -> Vec<u8> {
    if len == 0 || ptr.is_null() {
        Vec::new()
    } else {
        unsafe { Vec::from_raw_parts(ptr, len, len) }
    }
}

/// Take ownership of a host-allocated UTF-8 `string` buffer (`align = 1`) so it frees on drop.
unsafe fn lift_string(ptr: *mut u8, len: usize) -> String {
    let bytes = unsafe { lift_bytes(ptr, len) };
    String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// Lower a Rust `String` into a Canonical ABI `(ptr, len)` pair backed by `Box<[u8]>`.
fn lower_string(s: String) -> (*mut u8, usize) {
    let boxed = s.into_bytes().into_boxed_slice();
    let len = boxed.len();
    if len == 0 {
        (1 as *mut u8, 0)
    } else {
        let ptr = Box::into_raw(boxed) as *mut u8;
        (ptr, len)
    }
}

/// Free a `(ptr, len)` string previously returned by `lower_string`.
unsafe fn free_lowered_string(ptr: *mut u8, len: usize) {
    if len > 0 && !ptr.is_null() {
        let slice_ptr = std::ptr::slice_from_raw_parts_mut(ptr, len);
        unsafe { drop(Box::from_raw(slice_ptr)) };
    }
}

unsafe fn write_str_slot(base: *mut u8, word_offset: usize, s: String) {
    let (ptr, len) = lower_string(s);
    unsafe {
        *base.add(word_offset * WORD).cast::<*mut u8>() = ptr;
        *base.add((word_offset + 1) * WORD).cast::<usize>() = len;
    }
}

unsafe fn free_str_slot(base: *mut u8, word_offset: usize) {
    unsafe {
        let ptr = *base.add(word_offset * WORD).cast::<*mut u8>();
        let len = *base.add((word_offset + 1) * WORD).cast::<usize>();
        free_lowered_string(ptr, len);
    }
}

unsafe fn write_opt_str_slot(base: *mut u8, word_offset: usize, opt: Option<String>) {
    match opt {
        Some(s) => unsafe {
            *base.add(word_offset * WORD) = 1u8;
            write_str_slot(base, word_offset + 1, s);
        },
        None => unsafe {
            *base.add(word_offset * WORD) = 0u8;
        },
    }
}

unsafe fn free_opt_str_slot(base: *mut u8, word_offset: usize) {
    unsafe {
        if *base.add(word_offset * WORD) == 1u8 {
            free_str_slot(base, word_offset + 1);
        }
    }
}

#[unsafe(export_name = "warkdown:html/converter@0.1.0#html-to-markdown")]
pub unsafe extern "C" fn wit_html_to_markdown(
    html_ptr: *mut u8,
    html_len: usize,
    base_ptr: *mut u8,
    base_len: usize,
    use_readability: i32,
    strip_chrome: i32,
    add_title: i32,
) -> *mut u8 {
    let html_bytes = unsafe { lift_bytes(html_ptr, html_len) };
    let base_url = unsafe { lift_string(base_ptr, base_len) };
    let html_str = encoding::decode(&html_bytes, "", true);
    let md = crate::html_to_markdown(
        &html_str,
        &base_url,
        use_readability != 0,
        strip_chrome != 0,
        add_title != 0,
    );
    let ret = unsafe { (&raw mut RET_AREA.0).cast::<u8>() };
    unsafe { write_str_slot(ret, 0, md) };
    ret
}

#[unsafe(export_name = "cabi_post_warkdown:html/converter@0.1.0#html-to-markdown")]
pub unsafe extern "C" fn wit_post_html_to_markdown(ret: *mut u8) {
    unsafe { free_str_slot(ret, 0) };
}

#[unsafe(export_name = "warkdown:html/converter@0.1.0#extract-readability")]
pub unsafe extern "C" fn wit_extract_readability(
    html_ptr: *mut u8,
    html_len: usize,
    base_ptr: *mut u8,
    base_len: usize,
    keep_classes: i32,
    check_readerable: i32,
) -> *mut u8 {
    let html_bytes = unsafe { lift_bytes(html_ptr, html_len) };
    let base_url = unsafe { lift_string(base_ptr, base_len) };
    let html_str = encoding::decode(&html_bytes, "", true);
    let opts = ReadabilityOptions {
        base_url,
        keep_classes: keep_classes != 0,
        char_threshold: 500,
        keep_low_confidence: check_readerable == 0,
        check_readerable: check_readerable != 0,
        ..Default::default()
    };
    let ret = unsafe { (&raw mut RET_AREA.0).cast::<u8>() };
    match readability::extract(&html_str, &opts) {
        Some(art) => unsafe {
            *ret.add(0) = 1u8;
            write_str_slot(ret, 1, art.title);
            write_opt_str_slot(ret, 3, art.byline);
            write_opt_str_slot(ret, 6, art.excerpt);
            write_opt_str_slot(ret, 9, art.site_name);
            write_opt_str_slot(ret, 12, art.lang);
            write_opt_str_slot(ret, 15, art.dir);
            write_opt_str_slot(ret, 18, art.published_time);
            write_str_slot(ret, 21, art.html_content);
            write_str_slot(ret, 23, art.text_content);
            *ret.add(25 * WORD).cast::<u32>() = art.length.min(u32::MAX as usize) as u32;
        },
        None => unsafe {
            *ret.add(0) = 0u8;
        },
    }
    ret
}

#[unsafe(export_name = "cabi_post_warkdown:html/converter@0.1.0#extract-readability")]
pub unsafe extern "C" fn wit_post_extract_readability(ret: *mut u8) {
    unsafe {
        if *ret.add(0) == 1u8 {
            free_str_slot(ret, 1);
            free_opt_str_slot(ret, 3);
            free_opt_str_slot(ret, 6);
            free_opt_str_slot(ret, 9);
            free_opt_str_slot(ret, 12);
            free_opt_str_slot(ret, 15);
            free_opt_str_slot(ret, 18);
            free_str_slot(ret, 21);
            free_str_slot(ret, 23);
        }
    }
}

#[unsafe(export_name = "warkdown:html/converter@0.1.0#extract-readability-html")]
pub unsafe extern "C" fn wit_extract_readability_html(
    html_ptr: *mut u8,
    html_len: usize,
    base_ptr: *mut u8,
    base_len: usize,
    keep_classes: i32,
    check_readerable: i32,
) -> *mut u8 {
    let html_bytes = unsafe { lift_bytes(html_ptr, html_len) };
    let base_url = unsafe { lift_string(base_ptr, base_len) };
    let html_str = encoding::decode(&html_bytes, "", true);
    let opts = ReadabilityOptions {
        base_url,
        keep_classes: keep_classes != 0,
        char_threshold: 500,
        keep_low_confidence: check_readerable == 0,
        check_readerable: check_readerable != 0,
        ..Default::default()
    };
    let ret = unsafe { (&raw mut RET_AREA.0).cast::<u8>() };
    let out = readability::extract(&html_str, &opts).map(|a| a.to_standalone_html());
    unsafe { write_opt_str_slot(ret, 0, out) };
    ret
}

#[unsafe(export_name = "cabi_post_warkdown:html/converter@0.1.0#extract-readability-html")]
pub unsafe extern "C" fn wit_post_extract_readability_html(ret: *mut u8) {
    unsafe { free_opt_str_slot(ret, 0) };
}

#[unsafe(export_name = "warkdown:html/converter@0.1.0#render-page")]
pub unsafe extern "C" fn wit_render_page(
    url_ptr: *mut u8,
    url_len: usize,
    final_url_ptr: *mut u8,
    final_url_len: usize,
    status: i32,
    ct_ptr: *mut u8,
    ct_len: usize,
    body_ptr: *mut u8,
    body_len: usize,
    clipped: i32,
    archive_ptr: *mut u8,
    archive_len: usize,
    fetched_ptr: *mut u8,
    fetched_len: usize,
    max_bytes: i32,
    use_readability: i32,
) -> *mut u8 {
    let url = unsafe { lift_string(url_ptr, url_len) };
    let final_url = unsafe { lift_string(final_url_ptr, final_url_len) };
    let content_type = unsafe { lift_string(ct_ptr, ct_len) };
    let body = unsafe { lift_bytes(body_ptr, body_len) };
    let archive_url = unsafe { lift_string(archive_ptr, archive_len) };
    let fetched_at = unsafe { lift_string(fetched_ptr, fetched_len) };

    let max_b = if max_bytes <= 0 {
        page::DEFAULT_MAX_BYTES
    } else {
        max_bytes as usize
    };

    let input = PageInput {
        url,
        final_url,
        status: (status as u32 & 0xFFFF) as u16,
        content_type,
        body,
        clipped: clipped != 0,
    };
    let opts = RenderOptions {
        archive_url,
        fetched_at,
        max_bytes: max_b,
        use_readability: use_readability != 0,
        ..Default::default()
    };

    let (markdown, meta) = page::render(&input, &opts);
    let meta_json = meta.to_json_value().to_compact_string();

    let ret = unsafe { (&raw mut RET_AREA.0).cast::<u8>() };
    unsafe {
        write_str_slot(ret, 0, markdown);
        write_str_slot(ret, 2, meta.title);
        write_str_slot(ret, 4, meta.rendition);
        write_str_slot(ret, 6, meta.kind.as_str().to_string());
        *ret.add(8 * WORD) = if meta.truncated { 1u8 } else { 0u8 };
        *ret.add(8 * WORD + 4).cast::<u32>() = meta.bytes.min(u32::MAX as usize) as u32;
        write_str_slot(ret, 10, meta_json);
    }
    ret
}

#[unsafe(export_name = "cabi_post_warkdown:html/converter@0.1.0#render-page")]
pub unsafe extern "C" fn wit_post_render_page(ret: *mut u8) {
    unsafe {
        free_str_slot(ret, 0);
        free_str_slot(ret, 2);
        free_str_slot(ret, 4);
        free_str_slot(ret, 6);
        free_str_slot(ret, 10);
    }
}
