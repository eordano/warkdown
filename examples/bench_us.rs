//! Microsecond-precision + heap-allocation benchmark for `warkdown`.
//! Measures per-stage latency (µs), allocation count, and allocated bytes.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use warkdown::clean;
use warkdown::encoding;
use warkdown::html;
use warkdown::markdown;
use warkdown::page::{self, PageInput, RenderOptions};
use warkdown::readability::{self, ReadabilityOptions};

struct CountingAlloc;

static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static ALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        if new_size > layout.size() {
            ALLOC_BYTES.fetch_add(new_size - layout.size(), Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn reset_allocs() {
    ALLOC_COUNT.store(0, Ordering::Relaxed);
    ALLOC_BYTES.store(0, Ordering::Relaxed);
}

fn read_allocs() -> (usize, usize) {
    (
        ALLOC_COUNT.load(Ordering::Relaxed),
        ALLOC_BYTES.load(Ordering::Relaxed),
    )
}

fn measure<F, R>(iters: usize, mut f: F) -> (f64, f64, usize, usize)
where
    F: FnMut() -> R,
{
    for _ in 0..3 {
        std::hint::black_box(f());
    }
    let mut times_us = Vec::with_capacity(iters);
    reset_allocs();
    for _ in 0..iters {
        let t0 = Instant::now();
        let res = f();
        let dt = t0.elapsed().as_secs_f64() * 1_000_000.0;
        std::hint::black_box(res);
        times_us.push(dt);
    }
    let (allocs, bytes) = read_allocs();
    times_us.sort_by(|a, b| a.total_cmp(b));
    let median = times_us[times_us.len() / 2];
    let p95 = times_us[(times_us.len() * 95 / 100).min(times_us.len() - 1)];
    (median, p95, allocs / iters, bytes / iters)
}

fn bench_doc(name: &str, url: &str, bytes: &[u8], iters: usize) {
    let input = PageInput {
        url: url.to_string(),
        final_url: url.to_string(),
        status: 200,
        content_type: "text/html; charset=utf-8".to_string(),
        body: bytes.to_vec(),
        clipped: false,
    };
    let opts = RenderOptions {
        archive_url: "https://archive.example/1/".to_string(),
        fetched_at: "2026-12-19T15:00:00Z".to_string(),
        max_bytes: page::DEFAULT_MAX_BYTES,
        use_readability: true,
        ..Default::default()
    };

    let (med_total, p95_total, allocs_total, bytes_total) =
        measure(iters, || page::render(&input, &opts));

    let html_str = encoding::decode(bytes, "text/html; charset=utf-8", true);
    let (med_parse, _, allocs_parse, bytes_parse) = measure(iters, || html::parse(&html_str));
    let (med_clean, _, allocs_clean, bytes_clean) = measure(iters, || {
        let mut d = html::parse(&html_str);
        clean::clean(&mut d, url, true);
        d
    });
    let (med_rd, _, allocs_rd, bytes_rd) = measure(iters, || {
        readability::extract(
            &html_str,
            &ReadabilityOptions {
                base_url: url.to_string(),
                keep_classes: true,
                char_threshold: 500,
                keep_low_confidence: true,
                check_readerable: true,
                ..Default::default()
            },
        )
    });
    let mut parsed_clean = html::parse(&html_str);
    clean::clean(&mut parsed_clean, url, true);
    let (med_md, _, allocs_md, bytes_md) = measure(iters, || {
        let md = markdown::convert(&parsed_clean, parsed_clean.root);
        markdown::tidy(&md)
    });

    let (_, meta) = page::render(&input, &opts);
    println!(
        "{name:<24} ({:>6} B -> {:>6} B, {:<11}) | total: {:>8.1} µs (p95 {:>8.1} µs) | {:>6} allocs ({:>7.1} KiB)",
        bytes.len(),
        meta.bytes,
        meta.rendition,
        med_total,
        p95_total,
        allocs_total,
        bytes_total as f64 / 1024.0
    );
    println!(
        "   breakdown: parse={:.1}µs ({}a/{:.0}K) | parse+clean={:.1}µs ({}a/{:.0}K) | readability={:.1}µs ({}a/{:.0}K) | md+tidy={:.1}µs ({}a/{:.0}K)",
        med_parse,
        allocs_parse,
        bytes_parse as f64 / 1024.0,
        med_clean,
        allocs_clean,
        bytes_clean as f64 / 1024.0,
        med_rd,
        allocs_rd,
        bytes_rd as f64 / 1024.0,
        med_md,
        allocs_md,
        bytes_md as f64 / 1024.0,
    );
}

fn main() {
    let small = include_bytes!("../harness/corpus/01-install-guide.html");
    let news = include_bytes!("../harness/corpus/02-news-article.html");
    let modern = include_bytes!("../harness/corpus/11-modern-2026-docs.html");

    let para = "<p>Building a fast zero-dependency HTML parser, Mozilla Readability scorer, and Markdown converter in Rust gives compact binaries and instant startup, with <a href=\"/docs/perf\">benchmarks</a>, <strong>emphasis</strong>, and <code>inline_code()</code>.</p>\n";
    let large_44k = format!(
        "<!doctype html><html><head><title>Large 44K | Site</title></head><body>\
         <nav><a href=\"/\">Home</a></nav><main><article><h1>Large 44K</h1>{}\
         <pre><code class=\"language-rust\">fn main() {{}}</code></pre></article></main>\
         <footer>Copyright</footer></body></html>",
        para.repeat(200)
    );
    let huge_460k = format!(
        "<!doctype html><html><head><title>Huge 460K | Site</title></head><body>\
         <nav><a href=\"/\">Home</a></nav><main><article><h1>Huge 460K</h1>{}\
         <pre><code class=\"language-rust\">fn main() {{}}</code></pre></article></main>\
         <footer>Copyright</footer></body></html>",
        para.repeat(2000)
    );

    println!("=== warkdown µs & Allocation Benchmark ===");
    bench_doc("01-install-guide", "https://example.com/docs/guide", small, 500);
    bench_doc("02-news-article", "https://eng.example.com/posts/zero-dep", news, 300);
    bench_doc("11-modern-2026-docs", "https://docs.example.com/guide", modern, 500);
    bench_doc("large-44k-article", "https://example.com/44k", large_44k.as_bytes(), 100);
    bench_doc("huge-460k-article", "https://example.com/460k", huge_460k.as_bytes(), 20);
}
