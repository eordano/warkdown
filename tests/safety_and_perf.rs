//! Memory-safety, DoS-resistance, boundary-invariant, and O(N) runtime performance tests.

use std::time::Instant;
use warkdown::encoding;
use warkdown::html::{self, MAX_ATTRS_PER_ELEMENT, MAX_NODES};
use warkdown::json;
use warkdown::markdown;
use warkdown::page::{self, PageInput, RenderOptions};
use warkdown::readability::{self, ReadabilityOptions};

#[test]
fn hostile_deep_nesting_does_not_stack_overflow() {
    let deep_divs = format!("{}<p>leaf</p>{}", "<div>".repeat(5000), "</div>".repeat(5000));
    let md = warkdown::html_to_markdown(&deep_divs, "https://example.com", true, true, false);
    assert!(md.contains("leaf"));

    let deep_tables = format!(
        "{}<td>cell</td>{}",
        "<table><tr><td>".repeat(400),
        "</td></tr></table>".repeat(400)
    );
    let md_t = warkdown::html_to_markdown(&deep_tables, "", false, true, false);
    assert!(md_t.contains("cell"));

    let doc = html::parse(&deep_divs);
    let serialized = doc.serialize_node(doc.root);
    assert!(serialized.contains("leaf"));
}

#[test]
fn hostile_node_bomb_and_attr_bomb_are_capped() {
    let bomb = "<b></b>".repeat(MAX_NODES + 50_000);
    let doc = html::parse(&bomb);
    assert!(
        doc.nodes.len() <= MAX_NODES,
        "node count {} exceeded cap {MAX_NODES}",
        doc.nodes.len()
    );

    let mut attrs = String::from("<div");
    for i in 0..(MAX_ATTRS_PER_ELEMENT + 200) {
        attrs.push_str(&format!(" data-a{i}=\"v{i}\""));
    }
    attrs.push_str(">ok</div>");
    let doc2 = html::parse(&attrs);
    let div = doc2.find_first_tag(doc2.root, "div").unwrap();
    let count = doc2.attr_count(div);
    assert!(
        count <= MAX_ATTRS_PER_ELEMENT,
        "attr count {count} exceeded cap {MAX_ATTRS_PER_ELEMENT}"
    );
}

#[test]
fn unclosed_empty_links_tidy_is_linear_time() {
    let hostile = "[](abc".repeat(25_000);
    let t0 = Instant::now();
    let out = markdown::tidy(&hostile);
    let elapsed = t0.elapsed();
    assert!(out.starts_with("[](abc"));
    assert!(
        elapsed.as_millis() < 200,
        "tidy took {:?} on 25k unclosed links (possible O(N^2))",
        elapsed
    );
}

#[test]
fn bound_strictly_obeys_limit_for_tiny_and_multibyte_inputs() {
    let text = format!("```\n{}\n```\n", "🚀é中a".repeat(500));
    for limit in [0, 1, 2, 3, 4, 5, 10, 25, 64, 100, 150, 500, 2000] {
        let (cut, clipped) = markdown::bound(&text, limit);
        assert!(clipped);
        assert!(
            cut.len() <= limit,
            "bound({limit}) returned {} bytes: {:?}",
            cut.len(),
            cut
        );
    }
}

#[test]
fn hostile_json_depth_and_binary_fuzz_never_panic() {
    let deep_json = format!("{}{}", "[".repeat(2000), "]".repeat(2000));
    assert!(json::parse(&deep_json).is_err());

    let deep_obj = format!("{}{}", "{\"a\":".repeat(2000), "1".to_string() + &"}".repeat(2000));
    assert!(json::parse(&deep_obj).is_err());

    let nasty_samples: &[&[u8]] = &[
        b"",
        b"\x00\x00\xFF\xFE\x00<\x00p\x00>",
        b"\xFF\xFE\xFF\xFF\x80\x81\x9F<script><div a='unclosed",
        b"<!-- unclosed comment <p>hello",
        b"<![CDATA[unclosed cdata",
        b"&#9999999999999999999999; &#xFFFFFFFF; &notanentity; &;",
        b"<table><tr><td><table><tr><th>a</th><th>b</th></tr></table></td></tr></table>",
    ];
    for &sample in nasty_samples {
        let decoded = encoding::decode(sample, "text/html", true);
        assert!(!decoded.contains('\0'));
        let _ = warkdown::html_to_markdown(&decoded, "https://example.com", true, true, true);
        let _ = readability::extract(&decoded, &ReadabilityOptions::default());
    }
}

#[test]
fn large_realistic_document_is_fast() {
    let para = "<p>Building a fast zero-dependency HTML parser, Mozilla Readability scorer, and Markdown converter in Rust gives compact binaries and instant startup, with <a href=\"/docs/perf\">benchmarks</a>, <strong>emphasis</strong>, and <code>inline_code()</code>.</p>\n";
    let html = format!(
        "<!doctype html><html><head><title>Large Bench | Site</title></head><body>\
         <nav><a href=\"/\">Home</a></nav><main><article><h1>Large Bench</h1>{}\
         <pre><code class=\"language-rust\">fn main() {{}}</code></pre></article></main>\
         <footer>Copyright</footer></body></html>",
        para.repeat(2000)
    );

    let input = PageInput {
        url: "https://example.com/large".to_string(),
        final_url: "https://example.com/large".to_string(),
        status: 200,
        content_type: "text/html; charset=utf-8".to_string(),
        body: html.into_bytes(),
        clipped: false,
    };
    let opts = RenderOptions {
        archive_url: String::new(),
        fetched_at: "2026-12-19T14:00:00Z".to_string(),
        max_bytes: page::DEFAULT_MAX_BYTES,
        use_readability: true,
        ..Default::default()
    };

    let t0 = Instant::now();
    let (md, meta) = page::render(&input, &opts);
    let elapsed = t0.elapsed();

    assert_eq!(meta.rendition, "readability");
    assert!(!meta.truncated);
    assert!(md.len() <= page::DEFAULT_MAX_BYTES);
    let (md_cap, meta_cap) = page::render(&input, &RenderOptions { max_bytes: 256 * 1024, ..opts });
    assert!(meta_cap.truncated);
    assert!(md_cap.len() <= 256 * 1024);
    assert!(
        elapsed.as_millis() < 2500,
        "460 KiB page took {:?} even in debug build",
        elapsed
    );
}

#[test]
fn runtime_configurable_limits_report_hits_and_allow_raising() {
    // 1. Node cap: tight cap triggers hit, raising it recovers full document.
    let many_p = format!("<html><body>{}</body></html>", "<p>item</p>".repeat(50));
    let tight = html::ParseLimits {
        max_nodes: 20,
        ..Default::default()
    };
    let doc_tight = html::parse_with_limits(&many_p, tight);
    assert!(doc_tight.limits_hit.max_nodes);
    assert!(doc_tight.nodes.len() <= 20);
    let doc_ok = html::parse_with_limits(
        &many_p,
        html::ParseLimits {
            max_nodes: 500,
            ..Default::default()
        },
    );
    assert!(!doc_ok.limits_hit.max_nodes);

    // 2. Depth & attr caps + Markdown recursion depth cap + PageMeta reporting.
    let deep = format!(
        "<html><body>{}<p>leaf</p>{}</body></html>",
        "<div>".repeat(40),
        "</div>".repeat(40)
    );
    let doc_depth = html::parse_with_limits(
        &deep,
        html::ParseLimits {
            max_open_depth: 10,
            ..Default::default()
        },
    );
    assert!(doc_depth.limits_hit.max_open_depth);

    let mut attrs = String::from("<div ");
    for i in 0..20 {
        attrs.push_str(&format!("data-k{i}=\"v{i}\" "));
    }
    attrs.push_str(">hi</div>");
    let doc_attrs = html::parse_with_limits(
        &attrs,
        html::ParseLimits {
            max_attrs_per_element: 5,
            ..Default::default()
        },
    );
    assert!(doc_attrs.limits_hit.max_attrs_per_element);

    let (md_out, meta) = page::render(
        &PageInput {
            url: "https://example.com/deep".to_string(),
            final_url: "https://example.com/deep".to_string(),
            status: 200,
            content_type: "text/html; charset=utf-8".to_string(),
            body: deep.into_bytes(),
            clipped: false,
        },
        &RenderOptions {
            use_readability: false,
            max_md_depth: 12,
            ..Default::default()
        },
    );
    assert!(md_out.contains("leaf"));
    assert!(meta.limits_hit.max_md_depth);
    assert!(meta.to_json_value().to_compact_string().contains("\"limits_hit\":[\"max_md_depth\"]"));

    // 3. JSON custom depth cap.
    let nested_json = format!("{}{}", "[".repeat(30), "]".repeat(30));
    assert!(json::parse_with_max_depth(&nested_json, 10).is_err());
    assert!(json::parse_with_max_depth(&nested_json, 40).is_ok());

    // 4. CLI flags `--max-nodes` warn clearly on stderr when hit, and stay quiet when raised.
    let bin = env!("CARGO_BIN_EXE_warkdown");
    let mut child = std::process::Command::new(bin)
        .args(["--no-readability", "--max-nodes", "15"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn warkdown");
    use std::io::Write;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(many_p.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("--max-nodes"),
        "expected actionable --max-nodes warning on stderr, got: {stderr}"
    );
}

#[test]
fn strips_hidden_prompt_injection_styles_and_preserves_visible_styles() {
    let html = concat!(
        "<html><body><article><h1>Real Title</h1>",
        "<!-- hidden comment payload -->",
        "<p>Visible lead paragraph with real content.</p>",
        "<div style=\"display: none\">hidden-display</div>",
        "<div style=\"visibility: hidden !important\">hidden-visibility</div>",
        "<span style=\"opacity: 0; font-size: 0px\">hidden-opacity-font</span>",
        "<span style=\"opacity: 0.00\">hidden-opacity-float</span>",
        "<span style=\"font-size: 0rem\">hidden-font-rem</span>",
        "<span style=\"color: transparent\">hidden-transparent</span>",
        "<p style=\"text-indent: -9999px\">hidden-indent</p>",
        "<p hidden>hidden-attr</p>",
        "<p aria-hidden=\" TRUE \">hidden-aria</p>",
        "<p style=\"opacity: 0.5; font-size: 0.9em; text-indent: -12px\">Visible translucent caption.</p>",
        "</article></body></html>"
    );
    let md = warkdown::html_to_markdown(html, "https://example.com", true, true, false);
    assert!(md.contains("Real Title"), "got: {md}");
    assert!(md.contains("Visible lead paragraph"), "got: {md}");
    assert!(md.contains("Visible translucent caption"), "got: {md}");
    for secret in [
        "hidden comment payload",
        "hidden-display",
        "hidden-visibility",
        "hidden-opacity-font",
        "hidden-opacity-float",
        "hidden-font-rem",
        "hidden-transparent",
        "hidden-indent",
        "hidden-attr",
        "hidden-aria",
    ] {
        assert!(!md.contains(secret), "leaked {secret} in: {md}");
    }
}
