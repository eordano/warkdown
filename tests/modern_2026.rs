//! Tests for 2025-2026 web extraction & Markdown best practices imported from
//! Defuddle, Trafilatura, Readdown, and modern agentic pipelines.

use warkdown::page::{self, PageInput, RenderOptions};
use warkdown::readability::{self, ReadabilityOptions};

#[test]
fn katex_and_mathjax_standardize_to_clean_latex() {
    let html = r#"<!doctype html><html><head><title>Quantum Notes</title></head><body><main>
<h1>Energy Relation</h1>
<p>Inline KaTeX: <span class="katex"><span class="katex-mathml"><math><semantics><mrow><mi>E</mi></mrow><annotation encoding="application/x-tex">E = mc^2</annotation></semantics></math></span><span class="katex-html" aria-hidden="true"><span>E</span>=<span>mc</span>2</span></span>.</p>
<div class="katex-display"><span class="katex"><span class="katex-mathml"><math display="block"><semantics><annotation encoding="application/x-tex">\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}</annotation></semantics></math></span><span class="katex-html">visual spam</span></span></div>
<p>Legacy MathJax v2: <script type="math/tex">a^2 + b^2 = c^2</script></p>
<script type="math/tex; mode=display">\sum_{i=1}^n i = \frac{n(n+1)}{2}</script>
</main></body></html>"#;

    let md = warkdown::html_to_markdown(html, "https://math.example.com", false, true, false);
    assert!(md.contains("Inline KaTeX: $E = mc^2$."), "md:\n{md}");
    assert!(
        md.contains("$$\n\\int_0^\\infty e^{-x^2}\\,dx = \\frac{\\sqrt{\\pi}}{2}\n$$"),
        "md:\n{md}"
    );
    assert!(md.contains("Legacy MathJax v2: $a^2 + b^2 = c^2$"), "md:\n{md}");
    assert!(
        md.contains("$$\n\\sum_{i=1}^n i = \\frac{n(n+1)}{2}\n$$"),
        "md:\n{md}"
    );
    assert!(!md.contains("visual spam"), "md:\n{md}");
}

#[test]
fn shiki_code_blocks_gutters_copy_buttons_callouts_and_heading_anchors() {
    let html = r##"<!doctype html><html><head><title>Modern Docs</title></head><body><main>
<h1>Setup Guide <a class="header-anchor" href="#setup-guide">#</a></h1>
<h2>Configuration <a class="headerlink" href="#configuration">¶</a></h2>
<div class="markdown-alert markdown-alert-warning">
  <p class="markdown-alert-title">Warning</p>
  <p>Always pin your lockfile before deploying.</p>
</div>
<div class="admonition admonition-tip">
  <div class="admonition-title">Tip</div>
  <p>Use <code>warkdown</code> in WASM for zero cold-start latency.</p>
</div>
<div class="code-block" data-language="typescript">
  <span class="copy-button">Copy</span>
  <pre><code><span class="line">const x = 1;</span><span class="line">const y = x + 2;</span><span class="line">console.log(y);</span></code></pre>
</div>
<div class="highlight">
  <table><tr>
    <td class="hljs-ln-numbers">1\n2</td>
    <td><pre><code class="language-rust">fn main() {
    println!("clean");
}</code></pre></td>
  </tr></table>
</div>
</main></body></html>"##;

    let md = warkdown::html_to_markdown(html, "https://docs.example.com", false, true, false);
    assert!(md.contains("# Setup Guide\n"), "md:\n{md}");
    assert!(md.contains("## Configuration\n"), "md:\n{md}");
    assert!(!md.contains("#setup-guide"), "md:\n{md}");
    assert!(!md.contains('¶'), "md:\n{md}");
    assert!(
        md.contains("> [!WARNING]\n> Always pin your lockfile before deploying."),
        "md:\n{md}"
    );
    assert!(
        md.contains("> [!TIP]\n> Use `warkdown` in WASM for zero cold-start latency."),
        "md:\n{md}"
    );
    assert!(
        md.contains("```typescript\nconst x = 1;\nconst y = x + 2;\nconsole.log(y);\n```"),
        "md:\n{md}"
    );
    assert!(!md.contains("Copy"), "md:\n{md}");
    assert!(
        md.contains("```rust\nfn main() {\n    println!(\"clean\");\n}\n```"),
        "md:\n{md}"
    );
    assert!(!md.contains("1\\n2"), "md:\n{md}");
}

#[test]
fn lazy_images_picture_srcset_and_modern_clutter_stripping() {
    let html = r#"<!doctype html><html><head>
<title>Modern Blog Post | Substack</title>
<script type="application/ld+json">
{"@context":"https://schema.org","@graph":[
  {"@type":"WebSite","name":"Wrong Site Title"},
  {"@type":"BlogPosting","headline":"Modern Blog Post","author":{"name":"Linus"},"datePublished":"2026-11-01"}
]}
</script>
</head><body>
<div id="onetrust-consent-sdk" class="cookie-consent"><p>Manage your privacy preferences and accept all 400 tracking partners.</p></div>
<div class="announcement-bar"><p>Black Friday 80% off!</p></div>
<main><article>
  <h1>Modern Blog Post</h1>
  <p>Lazy image via data-src:</p>
  <img src="data:image/svg+xml;base64,PHN2Zz48L3N2Zz4=" data-src="/media/hero.webp" alt="Hero photo">
  <p>Picture element with srcset:</p>
  <picture>
    <source srcset="/img/chart-400.webp 400w, /img/chart-1200.webp 1200w" type="image/webp">
    <img src="" alt="Throughput chart">
  </picture>
  <div class="newsletter-signup"><h3>Subscribe to our newsletter!</h3><p>Get weekly spam in your inbox.</p></div>
</article></main>
</body></html>"#;

    let art = readability::extract(html, &ReadabilityOptions::default()).unwrap();
    assert_eq!(art.title, "Modern Blog Post");
    assert_eq!(art.byline.as_deref(), Some("Linus"));
    assert_eq!(art.published_time.as_deref(), Some("2026-11-01"));

    let input = PageInput {
        url: "https://blog.example.com/posts/modern".to_string(),
        final_url: "https://blog.example.com/posts/modern".to_string(),
        status: 200,
        content_type: "text/html; charset=utf-8".to_string(),
        body: html.as_bytes().to_vec(),
        clipped: false,
    };
    let (md, meta) = page::render(&input, &RenderOptions::default());
    assert!(
        md.contains("![Hero photo](https://blog.example.com/media/hero.webp)"),
        "md:\n{md}"
    );
    assert!(
        md.contains("![Throughput chart](https://blog.example.com/img/chart-1200.webp)"),
        "md:\n{md}"
    );
    for clutter in [
        "tracking partners",
        "Black Friday",
        "Subscribe to our newsletter",
    ] {
        assert!(!md.contains(clutter), "clutter '{clutter}' leaked:\n{md}");
    }
    assert!(meta.raw_bytes == html.len());
    assert!(meta.estimated_tokens > 0);
}

#[test]
fn real_world_jsonld_entities_form_safeguard_and_clean_block_spacing() {
    let wp_html = r#"<!doctype html><html><head>
<title>Here&#8217;s Why &#x2d; Site</title>
<script type="application/ld+json">
{"@type":"NewsArticle","headline":"Here&#8217;s Why Phones &amp; Cars Matter &#x2d; Tech News"}
</script>
</head><body><main><article>
  <h1>Here’s Why Phones &amp; Cars Matter</h1>
  <p>
    First paragraph with leading indentation should not emit a stray leading space in Markdown.
    It explains in full detail how modern embedded systems, cellular modems, and hardware security
    protocols work together across automotive and consumer devices in everyday production deployments.
  </p>
  <p>
    Second paragraph ensures Readability confidently extracts the full article body, with commas,
    technical terms, long prose sentences, and clean inline spacing across <strong>bold</strong> and
    <em>italic</em> spans so that Mozilla Readability scores it well above the readerable threshold.
  </p>
  <p>
    Third paragraph adds even more realistic journalistic prose, discussing regulatory oversight,
    supply chain auditing, firmware verification, and long-term maintenance guarantees for embedded fleets.
  </p>
</article></main></body></html>"#;

    let art = readability::extract(wp_html, &ReadabilityOptions::default()).unwrap();
    assert_eq!(art.title, "Here\u{2019}s Why Phones & Cars Matter - Tech News");

    let input = PageInput {
        url: "https://tech.example.com/story".to_string(),
        final_url: "https://tech.example.com/story".to_string(),
        status: 200,
        content_type: "text/html; charset=utf-8".to_string(),
        body: wp_html.as_bytes().to_vec(),
        clipped: false,
    };
    let (md, meta) = page::render(&input, &RenderOptions::default());
    assert_eq!(meta.title, "Here\u{2019}s Why Phones & Cars Matter - Tech News");
    assert!(!md.contains("&#8217;") && !md.contains("&#x2d;") && !md.contains("&amp;"), "raw entity leaked:\n{md}");
    let h1_count = md.lines().filter(|l| l.starts_with("# ")).count();
    assert_eq!(h1_count, 1, "expected single H1, got {h1_count}:\n{md}");
    assert!(md.contains("\nFirst paragraph"), "stray leading space in:\n{md}");
    assert!(!md.contains("\n First paragraph"), "stray leading space in:\n{md}");

    let form_html = r#"<!doctype html><html><head><title>Party RSVP</title></head><body>
<form action="/submit">
  <h1>Party RSVP</h1>
  <p>Please let us know whether you will attend the birthday celebration in July 2026 in Augsburg, and what dish or drinks you would like to bring along.</p>
  <input type="text" name="name" value="ignored">
  <button type="submit">Submit</button>
</form>
<footer>Footer note</footer>
</body></html>"#;
    let form_in = PageInput {
        url: "https://forms.example.com/rsvp".to_string(),
        final_url: "https://forms.example.com/rsvp".to_string(),
        status: 200,
        content_type: "text/html; charset=utf-8".to_string(),
        body: form_html.as_bytes().to_vec(),
        clipped: false,
    };
    let (form_md, _) = page::render(&form_in, &RenderOptions::default());
    assert!(form_md.contains("birthday celebration in July 2026"), "form prose dropped:\n{form_md}");
    assert!(!form_md.contains("Submit"), "button text leaked:\n{form_md}");
}
