//! Comprehensive test suite covering full page-markdown, HTML5, Readability, URL, and encoding parity.
//! HTML5 parsing, Readability extraction, encoding, URL resolution, JSON, and CLI behavior.

use std::collections::HashMap;
use warkdown::encoding;
use warkdown::fetch;
use warkdown::html;
use warkdown::json::{self, JsonValue};
use warkdown::markdown;
use warkdown::page::{self, ContentKind, PageInput, PageMeta, RenderOptions};
use warkdown::readability::{self, ReadabilityOptions};
use warkdown::url;

const ARTICLE: &[u8] = br#"<!doctype html><html><head><title>Install &amp; Use | Example</title>
<script>window.secret = "do-not-render";</script><style>body{color:red}</style></head>
<body><nav><a href="/">Home</a> <a href="/pricing">Pricing</a></nav>
<header><p>Site banner text</p></header>
<main><article><h1>Install guide</h1>
<p>Read the <a href="/docs/install">install docs</a> or <a href="javascript:alert(1)">click</a>.
Run it with snake_case_name and *stars*.</p>
<h2>Steps</h2><ol><li>Download</li><li>Run <code>make install</code></li></ol>
<ul><li>Linux<ul><li>NixOS</li></ul></li></ul>
<div class="highlight highlight-source-python"><pre>print("``` inside")</pre></div>
<pre><code class="language-bash">echo ok</code></pre>
<table><tr><th>OS</th><th>State</th></tr><tr><td>Linux</td><td>a|b</td></tr></table>
<img src="/logo.png" alt="Project logo"><img src="data:image/png;base64,AAAA" alt="inline">
<p hidden>hidden text</p><div aria-hidden="true">aria hidden</div>
</article></main>
<aside>Related posts</aside><footer>Copyright 2026</footer></body></html>"#;

fn make_page(body: &[u8]) -> PageInput {
    PageInput {
        url: "https://example.com/docs/guide".to_string(),
        final_url: "https://example.com/docs/guide".to_string(),
        status: 200,
        content_type: "text/html; charset=utf-8".to_string(),
        body: body.to_vec(),
        clipped: false,
    }
}

fn default_opts() -> RenderOptions {
    RenderOptions {
        archive_url: "https://fetch.example/artifacts/results/7/".to_string(),
        fetched_at: "2026-10-29T10:00:00Z".to_string(),
        max_bytes: page::DEFAULT_MAX_BYTES,
        use_readability: false,
        ..Default::default()
    }
}

fn parse_front_matter(md: &str) -> (HashMap<String, JsonValue>, String) {
    assert!(md.starts_with("---\n"), "missing front matter start: {md}");
    let rest = &md[4..];
    let (head, body) = rest
        .split_once("\n---\n\n")
        .expect("missing front matter separator");
    let mut map = HashMap::new();
    for line in head.lines() {
        let (k, v) = line.split_once(": ").expect("front matter key: value");
        let parsed = json::parse(v).unwrap_or_else(|_| panic!("bad JSON value for {k}: {v}"));
        map.insert(k.to_string(), parsed);
    }
    (map, body.to_string())
}

#[test]
fn test_front_matter_names_source_time_archive() {
    let (md, _meta) = page::render(&make_page(ARTICLE), &default_opts());
    let (fm, body) = parse_front_matter(&md);

    assert_eq!(
        fm["title"].as_str(),
        Some("Install & Use | Example")
    );
    assert_eq!(
        fm["source"].as_str(),
        Some("https://example.com/docs/guide")
    );
    assert_eq!(fm["fetched_at"].as_str(), Some("2026-10-29T10:00:00Z"));
    assert_eq!(
        fm["archive"].as_str(),
        Some("https://fetch.example/artifacts/results/7/")
    );
    assert_eq!(fm["http_status"].as_i64(), Some(200));
    assert_eq!(fm["rendition"].as_str(), Some("main"));
    assert_eq!(fm["truncated"].as_bool(), Some(false));
    assert!(!fm.contains_key("final_url"));
    assert!(body.starts_with("# Install & Use | Example\n"));
}

#[test]
fn test_structure_survives() {
    let (md, _) = page::render(&make_page(ARTICLE), &default_opts());
    let (_, body) = parse_front_matter(&md);

    assert!(body.contains("# Install guide"), "body:\n{body}");
    assert!(body.contains("## Steps"), "body:\n{body}");
    assert!(body.contains("1. Download"), "body:\n{body}");
    assert!(body.contains("`make install`"), "body:\n{body}");
    assert!(body.contains("- Linux\n  - NixOS"), "body:\n{body}");
    assert!(body.contains("```bash\necho ok\n```"), "body:\n{body}");
    assert!(
        body.contains("````python\nprint(\"``` inside\")\n````"),
        "body:\n{body}"
    );
    assert!(
        body.contains("| OS | State |\n| --- | --- |\n| Linux | a\\|b |"),
        "body:\n{body}"
    );
    assert!(
        body.contains("snake_case_name and *stars*"),
        "body:\n{body}"
    );
}

#[test]
fn test_links_are_absolute_and_scripts_go() {
    let (md, _) = page::render(&make_page(ARTICLE), &default_opts());
    let (_, body) = parse_front_matter(&md);

    assert!(body.contains("[install docs](https://example.com/docs/install)"));
    assert!(body.contains("![Project logo](https://example.com/logo.png)"));
    assert!(!body.contains("javascript:"));
    assert!(!body.contains("data:image"));
}

#[test]
fn test_boilerplate_is_dropped() {
    let (md, _) = page::render(&make_page(ARTICLE), &default_opts());
    for gone in [
        "do-not-render",
        "color:red",
        "Pricing",
        "Site banner",
        "Related posts",
        "Copyright",
        "hidden text",
        "aria hidden",
    ] {
        assert!(!md.contains(gone), "unexpected '{gone}' in:\n{md}");
    }
}

#[test]
fn test_layout_tables_icons_and_screen_reader_text() {
    let html = br#"<html><body><main><h2 class="sr-only">Repository navigation</h2>
<img src="/a.png" alt="@someone" width="40" height="40">
<table><tr><td><p>First comment</p></td></tr><tr><td><p>Second comment</p></td></tr></table>
<img src="https://example.com/diagram.png" alt="Architecture"></main></body></html>"#;
    let (md, _) = page::render(&make_page(html), &default_opts());
    let (_, body) = parse_front_matter(&md);

    assert!(body.contains("First comment\n\nSecond comment"), "body:\n{body}");
    assert!(!body.contains('|'), "body:\n{body}");
    assert!(!body.contains("@someone"), "body:\n{body}");
    assert!(!body.contains("Repository navigation"), "body:\n{body}");
    assert!(body.contains("![Architecture](https://example.com/diagram.png)"));
}

#[test]
fn test_readability_wins_when_it_keeps_most_text() {
    let art_html = r#"<div><h2>Install guide</h2><p>Read the <a href="https://example.com/docs/install">install docs</a>. Run it with snake_case_name and *stars*. Download Run make install Linux NixOS print echo ok OS State Linux a b</p></div>"#;
    let (md, meta) = page::render_with_hooks(
        &make_page(ARTICLE),
        &default_opts(),
        |_, _| Some(("Install guide".to_string(), art_html.to_string())),
        None::<fn(&str) -> Option<String>>,
    );
    assert_eq!(meta.rendition, "readability");
    let (_, body) = parse_front_matter(&md);
    assert!(body.starts_with("# Install guide\n"));
}

#[test]
fn test_thin_readability_falls_back_to_main() {
    let (_md, meta) = page::render_with_hooks(
        &make_page(ARTICLE),
        &default_opts(),
        |_, _| Some(("x".to_string(), "<p>Only</p>".to_string())),
        None::<fn(&str) -> Option<String>>,
    );
    assert_eq!(meta.rendition, "main");
}

#[test]
fn test_script_shell_is_rendered_in_a_browser() {
    let shell = br#"<html><head><title>App</title></head><body><div id="root"></div><script src="/app.js"></script></body></html>"#;
    let dom = format!(
        "<html><body><main><h1>Dashboard</h1><p>{}</p></main></body></html>",
        "Rendered content. ".repeat(20)
    );
    let (md, meta) = page::render_with_hooks(
        &make_page(shell),
        &default_opts(),
        |_, _| None,
        Some(move |_: &str| Some(dom.clone())),
    );
    assert_eq!(meta.rendition, "main+rendered");
    assert!(md.contains("# Dashboard"));
}

#[test]
fn test_redirect_and_status_are_recorded() {
    let mut p = make_page(b"<html><body><main><p>Gone</p></main></body></html>");
    p.final_url = "https://example.com/new".to_string();
    p.status = 404;
    let (md, _) = page::render(&p, &default_opts());
    let (fm, _) = parse_front_matter(&md);
    assert_eq!(fm["final_url"].as_str(), Some("https://example.com/new"));
    assert_eq!(fm["http_status"].as_i64(), Some(404));
}

#[test]
fn test_charset_from_header() {
    let mut body = b"<html><body><main><p>caf".to_vec();
    body.push(0xE9);
    body.extend_from_slice(b"</p></main></body></html>");
    let mut p = make_page(&body);
    p.content_type = "text/html; charset=iso-8859-1".to_string();
    let (md, _) = page::render(&p, &default_opts());
    assert!(md.contains("café"), "md:\n{md}");
}

#[test]
fn test_json_is_pretty_and_fenced() {
    let mut p = make_page(br#"{"name":"x","topics":["a","b"]}"#);
    p.content_type = "application/json".to_string();
    p.url = "https://api.github.com/repos/o/r".to_string();
    p.final_url = p.url.clone();
    let (md, meta) = page::render(&p, &default_opts());
    assert_eq!(meta.rendition, "json");
    assert!(md.contains("```json\n{\n  \"name\": \"x\","), "md:\n{md}");
}

#[test]
fn test_raw_markdown_passes_through() {
    let mut p = make_page(b"# Readme\n\nHello");
    p.content_type = "text/plain; charset=utf-8".to_string();
    p.url = "https://raw.githubusercontent.com/o/r/main/README.md".to_string();
    p.final_url = p.url.clone();
    let (md, meta) = page::render(&p, &default_opts());
    assert_eq!(meta.rendition, "markdown");
    assert!(md.contains("# Readme\n\nHello"));
}

#[test]
fn test_source_code_is_fenced_with_language() {
    let mut p = make_page(b"fn main() {}\n");
    p.content_type = "text/plain".to_string();
    p.url = "https://raw.githubusercontent.com/o/r/main/src/main.rs".to_string();
    p.final_url = p.url.clone();
    let (md, meta) = page::render(&p, &default_opts());
    assert_eq!(meta.rendition, "code");
    assert!(md.contains("```rust\nfn main() {}\n```"), "md:\n{md}");
}

#[test]
fn test_binary_is_described_not_rendered() {
    let mut p = make_page(b"\x89PNG\r\n\x1a\n\x00\x00");
    p.content_type = "image/png".to_string();
    p.url = "https://objects.githubusercontent.com/x.png".to_string();
    p.final_url = p.url.clone();
    let (md, meta) = page::render(&p, &default_opts());
    assert_eq!(meta.rendition, "binary");
    assert!(md.contains("Binary content (image/png, 10 bytes)"));
}

#[test]
fn test_sniffs_html_without_content_type() {
    assert_eq!(
        page::classify("", "https://e.com/", b"<!DOCTYPE html><html></html>"),
        ContentKind::Html
    );
    assert_eq!(
        page::classify("", "https://e.com/x", br#"{"a":1}"#),
        ContentKind::Json
    );
    assert_eq!(
        page::classify("", "https://e.com/x", b"\x00\x01\x02"),
        ContentKind::Binary
    );
}

#[test]
fn test_rendition_is_bounded_and_marked() {
    let mut html = String::from("<html><body><main>");
    let words = "word ".repeat(40);
    for i in 0..2000 {
        html.push_str(&format!("<p>paragraph {i} {words}</p>"));
    }
    html.push_str("</main></body></html>");

    let mut opts = default_opts();
    opts.max_bytes = 32 * 1024;
    let (md, meta) = page::render(&make_page(html.as_bytes()), &opts);
    assert!(md.len() <= 32 * 1024);
    assert!(meta.truncated);
    let (fm, _) = parse_front_matter(&md);
    assert_eq!(fm["truncated"].as_bool(), Some(true));
    assert!(md.contains("[truncated: rendition exceeds"));
}

#[test]
fn test_bound_keeps_utf8_and_closes_fence() {
    let text = format!("```\n{}\n{}", "é".repeat(5000), "x\n".repeat(100));
    let (cut, clipped) = markdown::bound(&text, 4000);
    assert!(clipped);
    assert!(cut.len() <= 4000);
    let fence_lines = cut.lines().filter(|l| l.starts_with("```")).count();
    assert_eq!(fence_lines % 2, 0, "unclosed fence in:\n{cut}");
}

#[test]
fn test_clipped_fetch_is_marked() {
    let mut p = make_page(b"<html><body><main><p>start</p></main></body></html>");
    p.clipped = true;
    let (_, meta) = page::render(&p, &default_opts());
    assert!(meta.truncated);
}

#[test]
fn test_tidy_collapses_blank_lines_outside_fences() {
    assert_eq!(
        markdown::tidy("a\n\n\n\nb\n```\n\n\n\nc\n```\n[](x)\n"),
        "a\n\nb\n```\n\n\n\nc\n```\n"
    );
}

#[test]
fn test_redirect_chain_and_final_redirect() {
    let raw = "HTTP/1.1 301 Moved\r\nLocation: /b\r\n\r\n\
               HTTP/2 302\r\nlocation: https://other.example/c\r\n\r\n\
               HTTP/2 200\r\ncontent-type: text/html; charset=utf-8\r\n\r\n";
    assert_eq!(
        fetch::parse_headers(raw, "https://example.com/a"),
        (
            Some(200),
            "text/html; charset=utf-8".to_string(),
            "https://other.example/c".to_string()
        )
    );

    let raw2 = "HTTP/1.1 302 Found\r\nLocation: https://x.example/\r\n\r\n";
    assert_eq!(fetch::parse_headers(raw2, "https://example.com/").0, Some(302));
}

#[test]
fn test_front_matter_escapes() {
    let meta = PageMeta {
        title: "a \"quoted\"\ntitle".to_string(),
        source: String::new(),
        final_url: String::new(),
        fetched_at: String::new(),
        http_status: 0,
        content_type: String::new(),
        archive: String::new(),
        rendition: String::new(),
        truncated: false,
        source_clipped: false,
        kind: ContentKind::Html,
        bytes: 0,
        raw_bytes: 0,
        estimated_tokens: 0,
        limits_hit: Default::default(),
    };
    let text = page::front_matter(&meta);
    assert!(text.contains("title: \"a \\\"quoted\\\"\\ntitle\""));
    assert!(text.contains("truncated: false"));
}

#[test]
fn test_readability_extracts_realistic_article() {
    let blog_html = r#"<!doctype html>
<html lang="en">
<head>
  <title>Zero-Dependency Parsing in Rust | Engineering Blog</title>
  <meta property="og:site_name" content="Engineering Blog">
  <meta name="author" content="Ada Lovelace">
  <script type="application/ld+json">
    {"headline": "Zero-Dependency Parsing in Rust", "author": {"name": "Ada Lovelace"}, "datePublished": "2026-12-19"}
  </script>
</head>
<body>
  <header class="site-header">
    <nav class="main-menu"><a href="/">Home</a><a href="/blog">Blog</a><a href="/about">About</a></nav>
  </header>
  <div class="layout">
    <aside class="sidebar">
      <div class="widget"><h3>Trending</h3><ul><li><a href="/1">Post 1</a></li><li><a href="/2">Post 2</a></li><li><a href="/3">Post 3</a></li></ul></div>
    </aside>
    <article class="post-content">
      <h1>Zero-Dependency Parsing in Rust</h1>
      <p>Building an HTML parser, readability engine, and markdown emitter in a single zero-dependency Rust crate gives tiny binaries and instant startup, while also compiling cleanly to WebAssembly.</p>
      <p>Traditional pipelines stack Python, BeautifulSoup, markdownify, Node.js, and jsdom on top of each other, burning hundreds of megabytes of container image size and slow cold starts on every single fetched page.</p>
      <p>By using an arena-allocated DOM with intrusive sibling links, every DOM mutation such as decompose, unwrap, and rename runs in O(1) time without per-node heap allocations or reference counting cycles.</p>
      <pre><code class="language-rust">fn main() { println!("hello wasm"); }</code></pre>
      <p>See the <a href="/docs/design">architecture notes</a> for benchmarks and memory measurements.</p>
      <div class="share-buttons"><a href="/share/tw">Share on Twitter</a> <a href="/share/hn">Share on HN</a></div>
    </article>
  </div>
  <section id="comments" class="comments-area">
    <p>User123: Nice post, thanks for sharing!</p>
  </section>
  <footer class="site-footer"><p>Copyright 2026 Engineering Blog. All rights reserved.</p></footer>
</body>
</html>"#;

    let opts = ReadabilityOptions {
        base_url: "https://eng.example.com/posts/zero-dep".to_string(),
        keep_classes: true,
        char_threshold: 500,
        keep_low_confidence: true,
        check_readerable: false,
        ..Default::default()
    };
    let art = readability::extract(blog_html, &opts).expect("should extract article");
    assert_eq!(art.title, "Zero-Dependency Parsing in Rust");
    assert_eq!(art.byline.as_deref(), Some("Ada Lovelace"));
    assert_eq!(art.site_name.as_deref(), Some("Engineering Blog"));
    assert_eq!(art.lang.as_deref(), Some("en"));
    assert_eq!(art.published_time.as_deref(), Some("2026-12-19"));

    assert!(art.html_content.contains("arena-allocated DOM"));
    assert!(art.html_content.contains("https://eng.example.com/docs/design"));
    assert!(art.html_content.contains("language-rust"));

    assert!(!art.text_content.contains("Trending"));
    assert!(!art.text_content.contains("Share on Twitter"));
    assert!(!art.text_content.contains("User123"));
    assert!(!art.text_content.contains("All rights reserved"));

    let standalone = art.to_standalone_html();
    assert!(standalone.contains("<title>Zero-Dependency Parsing in Rust</title>"));

    let mut p = make_page(blog_html.as_bytes());
    p.url = "https://eng.example.com/posts/zero-dep".to_string();
    p.final_url = p.url.clone();
    let mut ropts = default_opts();
    ropts.use_readability = true;
    let (md, meta) = page::render(&p, &ropts);
    assert_eq!(meta.rendition, "readability");
    assert!(md.contains("```rust\nfn main() { println!(\"hello wasm\"); }\n```"));
    assert!(md.contains("[architecture notes](https://eng.example.com/docs/design)"));
}

#[test]
fn test_html_malformed_implicit_closes_and_entities() {
    let messy = "<p>One<p>Two<ul><li>A<li>B</ul><p>&mdash; &#x1F680; &#151; &copy; &amp;lt;</p><script>if (a < b) { x = '</div>'; }</script>";
    let doc = html::parse(messy);
    let md = warkdown::html_to_markdown(messy, "", false, false, false);
    assert!(md.contains("One\n\nTwo"), "md:\n{md}");
    assert!(md.contains("- A\n- B"), "md:\n{md}");
    assert!(md.contains("— 🚀 — © &lt;"), "md:\n{md}");
    assert!(!md.contains("a < b"));
    let _ = doc;
}

#[test]
fn test_url_resolution_rfc3986() {
    let base = "https://example.com/a/b/c?x=1#top";
    assert_eq!(url::resolve(base, "/root"), "https://example.com/root");
    assert_eq!(url::resolve(base, "rel.html"), "https://example.com/a/b/rel.html");
    assert_eq!(url::resolve(base, "../up"), "https://example.com/a/up");
    assert_eq!(url::resolve(base, "//cdn.net/f.js"), "https://cdn.net/f.js");
    assert_eq!(url::resolve(base, "?q=2"), "https://example.com/a/b/c?q=2");
    assert_eq!(url::resolve(base, "http://other.org/z"), "http://other.org/z");
}

#[test]
fn test_encoding_bom_and_meta_charset() {
    let bom_utf8 = b"\xEF\xBB\xBFhello \xC3\xA9";
    assert_eq!(encoding::decode(bom_utf8, "", false), "hello é");

    let mut win1252 = b"<html><head><meta charset=\"windows-1252\"></head><body>".to_vec();
    win1252.extend_from_slice(&[0x93, b'5', 0x80, 0x94]);
    win1252.extend_from_slice(b"</body></html>");
    let decoded = encoding::decode(&win1252, "text/html", true);
    assert!(decoded.contains("“5€”"), "decoded: {decoded}");
}
