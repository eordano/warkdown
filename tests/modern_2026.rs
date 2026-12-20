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

#[test]
fn pre_block_indentation_and_no_markdown_links_inside_code() {
    let html = r#"<!doctype html><html><head><title>Code Formatting</title></head><body><main>
<pre><code class="language-python"><div class="line">def greet(name):</div><div class="line">    if name:</div><div class="line">        return f"hi {name}"</div></code></pre>
<pre><code class="language-go">import <a href="https://pkg.go.dev/fmt">"fmt"</a>
func main() { fmt.Println("ok") }</code></pre>
</main></body></html>"#;

    let md = warkdown::html_to_markdown(html, "https://code.example.com", false, true, false);
    assert!(
        md.contains("```python\ndef greet(name):\n    if name:\n        return f\"hi {name}\"\n```"),
        "python indentation lost:\n{md}"
    );
    assert!(
        md.contains("```go\nimport \"fmt\"\nfunc main() { fmt.Println(\"ok\") }\n```"),
        "markdown link leaked inside code:\n{md}"
    );
    assert!(!md.contains("[\"fmt\"]("), "md:\n{md}");
}

#[test]
fn table_rowspan_and_colspan_grid_alignment() {
    let html = r#"<!doctype html><html><head><title>Table Spans</title></head><body><main>
<table>
  <thead>
    <tr><th>Group</th><th>Layer</th><th>Protocol</th></tr>
  </thead>
  <tbody>
    <tr><td rowspan="2">Host</td><td>Application</td><td>HTTP</td></tr>
    <tr><td>Transport</td><td>TCP</td></tr>
    <tr><td>Media</td><td colspan="2">Ethernet</td></tr>
  </tbody>
</table>
</main></body></html>"#;

    let md = warkdown::html_to_markdown(html, "https://tables.example.com", false, true, false);
    assert!(
        md.contains("| Group | Layer | Protocol |"),
        "header missing:\n{md}"
    );
    assert!(
        md.contains("| Host | Application | HTTP |"),
        "row 1 misaligned:\n{md}"
    );
    assert!(
        md.contains("|  | Transport | TCP |"),
        "rowspan shift broken:\n{md}"
    );
    assert!(
        md.contains("| Media | Ethernet |  |"),
        "colspan padding broken:\n{md}"
    );
}

#[test]
fn mediawiki_math_github_textarea_and_duplicate_alt() {
    let html = r#"<!doctype html><html><head><title>Wiki &amp; Source</title></head><body><main>
<p>Euler identity: <span class="mwe-math-element"><math alttext="{\displaystyle e^{i\pi}+1=0}"><semantics><mrow><msup><mi>e</mi><mrow><mi>i</mi><mi>&#960;</mi></mrow></msup></mrow></semantics></math><img src="/math/euler.svg" alt="ignored"></span>.</p>
<img alt="" src="/img/diagram.png" alt="Architecture diagram">
<textarea id="read-only-cursor-text-area">export function wrap(s: string): string {
  return s.trim();
}</textarea>
</main></body></html>"#;

    let md = warkdown::html_to_markdown(html, "https://wiki.example.com", false, true, false);
    assert!(
        md.contains("Euler identity: $e^{i\\pi}+1=0$."),
        "mediawiki math missing:\n{md}"
    );
    assert!(
        md.contains("![Architecture diagram](https://wiki.example.com/img/diagram.png)"),
        "duplicate non-empty alt lost:\n{md}"
    );
    assert!(
        md.contains("```\nexport function wrap(s: string): string {\n  return s.trim();\n}\n```"),
        "hydrated code textarea dropped:\n{md}"
    );
}

#[test]
fn readability_preserves_lists_math_galleries_and_strips_clutter() {
    let html = r#"<!doctype html><html><head>
<title>Systems Design&#x2014;Open Access | Journal</title>
</head><body>
<div id="sidebar"><p>Popular sidebar navigation links and archive widgets.</p></div>
<main><article>
  <h1>Systems Design — Open Access</h1>
  <p>
    Building resilient distributed storage engines requires careful coordination between write-ahead
    logging, compaction scheduling, checksum verification, and predictable memory bounds under heavy
    concurrent workloads across commodity NVMe arrays.
  </p>
  <p>
    In practice, operators measure tail latency across p99 and p999 percentiles while balancing
    replication factor, read amplification, write amplification, and space amplification against
    real hardware budgets and recovery time objectives.
  </p>
  <p>
    Deterministic simulation testing complements production telemetry by injecting network
    partitions, clock skew, silent bit flips, and power-loss crashes before a single byte of
    customer traffic ever reaches a newly deployed storage release.
  </p>
  <div class="equation"><mjx-container display="true"><math display="block"><semantics><annotation encoding="application/x-tex">L = \lambda W</annotation></semantics></math></mjx-container></div>
  <div class="gallery">
    <img src="/img/rack-a.jpg" alt="Rack A">
    <img src="/img/rack-b.jpg" alt="Rack B">
  </div>
  <h2>See also</h2>
  <ul>
    <li><a href="https://example.org/lsm">Log-Structured Merge Trees</a></li>
    <li><a href="https://example.org/raft">Raft Consensus Specification</a></li>
    <li><a href="https://example.org/wal">Write-Ahead Logging Patterns</a></li>
  </ul>
  <div id="comments">
    <div class="comment-body"><p>First commenter debating unrelated topics with lots of words, commas, and discussion noise.</p></div>
  </div>
  <div id="labstabs"><p>Bibliographic Explorer Toggle</p></div>
</article></main>
</body></html>"#;

    let input = PageInput {
        url: "https://journal.example.com/systems".to_string(),
        final_url: "https://journal.example.com/systems".to_string(),
        status: 200,
        content_type: "text/html; charset=utf-8".to_string(),
        body: html.as_bytes().to_vec(),
        clipped: false,
    };
    let (md, _) = page::render(&input, &RenderOptions::default());

    let h1_count = md.lines().filter(|l| l.starts_with("# ")).count();
    assert_eq!(h1_count, 1, "duplicate H1 not deduped:\n{md}");
    assert!(md.contains("$$\nL = \\lambda W\n$$"), "display math dropped:\n{md}");
    assert!(md.contains("![Rack A](https://journal.example.com/img/rack-a.jpg)"), "gallery dropped:\n{md}");
    assert!(md.contains("![Rack B](https://journal.example.com/img/rack-b.jpg)"), "gallery dropped:\n{md}");
    assert!(md.contains("[Log-Structured Merge Trees](https://example.org/lsm)"), "reference list dropped:\n{md}");
    assert!(md.contains("[Raft Consensus Specification](https://example.org/raft)"), "reference list dropped:\n{md}");
    assert!(!md.contains("First commenter"), "comments leaked:\n{md}");
    assert!(!md.contains("Bibliographic Explorer"), "labstabs leaked:\n{md}");
    assert!(!md.contains("Popular sidebar"), "sidebar leaked:\n{md}");
}

#[test]
fn inline_spacing_block_in_anchor_multiblock_strong_and_blockquote_gaps() {
    let html = r#"<!doctype html><html><head><title>Inline &amp; Block Edge Cases</title></head><body><main>
<p>Read<a href="https://example.com/a"> the guide </a>and run<code> warkdown </code>now.</p>
<div><a href="https://example.com/card"><h3>Card Title</h3><div>Card subtitle</div></a></div>
<strong><ul><li>First item</li><li>Second item</li></ul></strong>
<blockquote><p>Quote paragraph one.</p><div></div><p>Quote paragraph two.</p></blockquote>
</main></body></html>"#;

    let md = warkdown::html_to_markdown(html, "https://edges.example.com", false, true, false);
    assert!(
        md.contains("Read [the guide](https://example.com/a) and run `warkdown` now."),
        "boundary whitespace collapsed:\n{md}"
    );
    assert!(
        md.contains("[Card Title Card subtitle](https://example.com/card)"),
        "block-in-anchor malformed:\n{md}"
    );
    assert!(!md.contains("[### Card Title"), "heading marker leaked in anchor:\n{md}");
    assert!(!md.contains("**- First item"), "broken multi-block strong:\n{md}");
    assert!(md.contains("- First item\n- Second item"), "list dropped inside strong:\n{md}");
    assert!(!md.contains(">\n>\n"), "consecutive empty blockquote lines:\n{md}");
    assert!(
        md.contains("> Quote paragraph one.\n>\n> Quote paragraph two."),
        "blockquote spacing broken:\n{md}"
    );
}

#[test]
fn dd_pre_callout_gaps_nested_table_hr_and_spacer_layout_table() {
    let html = r#"<!doctype html><html><head><title>Structural Edge Cases</title></head><body><main>
<dl>
  <dt>Registration Procedure</dt>
  <dd><pre>Specification Required</pre></dd>
  <dt>Expert</dt>
  <dd><pre>Review Team</pre></dd>
</dl>
<div class="admonition note">
  <p class="admonition-title">Course</p>
  <p>First paragraph of the note.</p>
  <p>Second paragraph of the note.</p>
</div>
<table>
  <thead><tr><th>ID</th><th>Details</th></tr></thead>
  <tbody>
    <tr><td>0</td><td><table><tr><td>status</td><td>done</td></tr></table><hr>ok</td></tr>
  </tbody>
</table>
<table border="0">
  <tr><td></td><td></td><td>Forum comment inside 3-column spacer layout table.</td></tr>
  <tr><td></td><td></td><td>Second forum comment row.</td></tr>
</table>
</main></body></html>"#;

    let md = warkdown::html_to_markdown(html, "https://struct.example.com", false, true, false);
    assert!(!md.contains(": ```"), "dd glued fence to colon:\n{md}");
    let fence_lines = md.lines().filter(|l| l.trim() == "```").count();
    assert_eq!(fence_lines % 2, 0, "unclosed fence in:\n{md}");
    assert!(!md.contains(">\n>\n"), "double blank blockquote lines in callout:\n{md}");
    assert!(
        md.contains("> [!NOTE]\n> Course\n>\n> First paragraph of the note.\n>\n> Second paragraph of the note."),
        "callout formatting broken:\n{md}"
    );
    assert!(md.contains("| 0 | status done ok |"), "nested table or hr broke cell:\n{md}");
    assert!(
        md.contains("Forum comment inside 3-column spacer layout table.")
            && !md.contains("|  |  | Forum comment"),
        "spacer layout table not unwrapped:\n{md}"
    );
}

#[test]
fn inline_whitespace_only_tags_adjacent_emphasis_links_and_images() {
    let html = r#"<!doctype html><html><head><title>Inline Delimiters</title></head><body><main>
<p><strong>More</strong><strong> </strong><strong>streamlined</strong> and <strong>F</strong><strong>igure 1</strong> plus <strong>vaccine</strong><strong>:</strong></p>
<p><em><strong>*</strong> Footnote explanation.</em></p>
<p><span>found</span><a href="https://example.com"> </a><a href="https://example.com/a">about</a><a href="https://example.com/b">two</a></p>
<p><img src="https://example.com/pic.png" alt="Diagram"><span>Next sentence starts here.</span></p>
</main></body></html>"#;

    let md = warkdown::html_to_markdown(html, "https://inline.example.com", false, true, false);
    assert!(!md.contains("****"), "adjacent emphasis emitted ****:\n{md}");
    assert!(md.contains("**More** **streamlined**"), "whitespace-only strong dropped space:\n{md}");
    assert!(md.contains("**Figure 1**"), "adjacent strong not merged:\n{md}");
    assert!(md.contains("**vaccine:**"), "adjacent strong colon not merged:\n{md}");
    assert!(!md.contains("******"), "bare star footnote emitted 6 stars:\n{md}");
    assert!(
        md.contains("found [about](https://example.com/a) [two](https://example.com/b)"),
        "adjacent or whitespace-only links glued:\n{md}"
    );
    assert!(
        md.contains("![Diagram](https://example.com/pic.png) Next sentence starts here."),
        "inline image glued to following text:\n{md}"
    );
}

#[test]
fn non_li_list_children_mathjax_text_delimiters_and_html5_entities() {
    let html = r#"<!doctype html><html><head><title>Lists &amp; MathJax</title></head><body><main>
<ol>
  <li>Parsing step</li>
  <ol>
    <div class="note">Nested block directly inside ol without li wrapper.</div>
    <pre><code class="language-python">parse_all()</code></pre>
  </ol>
</ol>
<p>Wait&mldr; map \(x(t)\) to \(y(t)\) while keeping <code>\(literal\)</code> intact.</p>
<p>\[ a = \frac{1}{2}\sqrt{2} \]</p>
<p>\begin{equation} E = mc^2 \end{equation}</p>
</main></body></html>"#;

    let md = warkdown::html_to_markdown(html, "https://math.example.com", false, true, false);
    assert!(md.contains("Nested block directly inside ol without li wrapper."), "non-li child dropped:\n{md}");
    assert!(md.contains("parse_all()"), "nested pre inside ol dropped:\n{md}");
    assert!(md.contains("Wait\u{2026}"), "&mldr; not decoded:\n{md}");
    assert!(md.contains("map $x(t)$ to $y(t)$ while keeping `\\(literal\\)` intact."), "inline mathjax broken:\n{md}");
    assert!(md.contains("$$\na = \\frac{1}{2}\\sqrt{2}\n$$"), "display mathjax \\[ broken:\n{md}");
    assert!(md.contains("$$\n\\begin{equation} E = mc^2 \\end{equation}\n$$"), "bare \\begin{{equation}} broken:\n{md}");
}

#[test]
fn dominant_aside_xml_body_chunked_article_heavy_comments_and_dialogs() {
    // 1. Dominant prose <aside> preserved; link-heavy archive <aside> dropped.
    let aside_html = r#"<!doctype html><html><head><title>Aside Essay</title></head><body>
<aside class="rich-text">
  <h1>Aside Essay</h1>
  <p>Some web builders place the entire primary essay inside an aside element with long, well-structured paragraphs, technical detail, commas, and zero navigation link density.</p>
  <p>Preserving dominant low-link-density aside containers ensures full prose recovery while still removing traditional navigation sidebars and archive link lists cleanly.</p>
</aside>
</body></html>"#;
    let (aside_md, _) = page::render(
        &PageInput {
            url: "https://aside.example.com/post".into(),
            final_url: "https://aside.example.com/post".into(),
            status: 200,
            content_type: "text/html".into(),
            body: aside_html.as_bytes().to_vec(),
            clipped: false,
        },
        &RenderOptions::default(),
    );
    assert!(aside_md.contains("entire primary essay inside an aside"), "dominant prose aside dropped:\n{aside_md}");

    // 2. XML with nested <BODY> extracts all sections, and malformed nested <html><body> still works.
    let xml_doc = r#"<?xml version="1.0"?><GUIDE><STYLEPOINT><BODY><p>First short note.</p></BODY></STYLEPOINT><STYLEPOINT><BODY><p>Second major section with real style guidance and detailed naming rules.</p></BODY></STYLEPOINT></GUIDE>"#;
    let (xml_md, _) = page::render(
        &PageInput {
            url: "https://xml.example.com/guide.xml".into(),
            final_url: "https://xml.example.com/guide.xml".into(),
            status: 200,
            content_type: "text/html".into(),
            body: xml_doc.as_bytes().to_vec(),
            clipped: false,
        },
        &RenderOptions::default(),
    );
    assert!(xml_md.contains("Second major section with real style guidance"), "xml truncated at nested BODY:\n{xml_md}");

    let nested_html = r#"<html><head><html><head><title>Nested</title></head><body><p>Recovered body inside malformed nested html document.</p></body></html></head></html>"#;
    let (nested_md, _) = page::render(
        &PageInput {
            url: "https://nested.example.com/post".into(),
            final_url: "https://nested.example.com/post".into(),
            status: 200,
            content_type: "text/html".into(),
            body: nested_html.as_bytes().to_vec(),
            clipped: false,
        },
        &RenderOptions::default(),
    );
    assert!(nested_md.contains("Recovered body inside malformed nested html"), "malformed nested html dropped:\n{nested_md}");

    // 3. Heavy #comments with <article class="comment-body"> (>50% of page) stripped; dialogs, audio, eyebrow H1 dedup, grid cells, chunked article, and code textarea lang.
    let comments_blob = "<article class=\"comment-body\"><p>Comment noise debating unrelated topics with lots of words, commas, and discussion filler text.</p></article>".repeat(25);
    let rich_html = format!(
        r#"<!doctype html><html><head><title>Deep Architecture · Tech Blog</title></head><body>
<details-dialog role="dialog"><h1>Hidden Modal Dialog</h1><p>Clone or download repository zip</p></details-dialog>
<main>
  <a href="/category/systems">Systems</a>
  <h1>Deep Architecture</h1>
  <audio>Your browser does not support the audio element.</audio>
  <div class="chunks">
    <div class="chunk-a">
      <p>Chunk one describes the core storage architecture in detail, including write-ahead logs, page caches, checksum verification, and predictable tail latency across large clusters.</p>
      <p>Additional context in chunk one discusses replication protocols, quorum reads, linearizable metadata updates, and zero-downtime rolling upgrades in production deployments.</p>
    </div>
    <div class="chunk-b">
      <p>Chunk two covers compaction scheduling, tiered cold storage, background scrubbing, and deterministic fault injection testing that catches subtle durability regressions early.</p>
      <p>Together both chunks form the complete essay, ensuring multi-chunk editorial layouts never truncate halfway through or drag in unrelated footer widgets.</p>
      <div class="spec-cell"><p>120Hz</p></div>
    </div>
  </div>
  <div class="article-body__footer"><p>More from Tech Blog unrelated recirculation cards</p></div>
  <div id="comments" class="comments-area">{comments_blob}</div>
</main>
</body></html>"#
    );
    let (rich_md, meta) = page::render(
        &PageInput {
            url: "https://blog.example.com/deep".into(),
            final_url: "https://blog.example.com/deep".into(),
            status: 200,
            content_type: "text/html".into(),
            body: rich_html.as_bytes().to_vec(),
            clipped: false,
        },
        &RenderOptions::default(),
    );
    assert_eq!(meta.rendition, "readability", "heavy comments broke readability:\n{rich_md}");
    assert!(rich_md.contains("Chunk one describes"), "chunk 1 missing:\n{rich_md}");
    assert!(rich_md.contains("Chunk two covers"), "chunk 2 missing:\n{rich_md}");
    assert!(rich_md.contains("120Hz"), "short grid cell dropped:\n{rich_md}");
    assert!(!rich_md.contains("Comment noise"), "comments leaked:\n{rich_md}");
    assert!(!rich_md.contains("Hidden Modal Dialog"), "dialog modal leaked:\n{rich_md}");
    assert!(!rich_md.contains("does not support the audio"), "audio fallback leaked:\n{rich_md}");
    assert!(!rich_md.contains("unrelated recirculation"), "article-body__footer leaked:\n{rich_md}");
    let h1s = rich_md.lines().filter(|l| l.starts_with("# ")).count();
    assert_eq!(h1s, 1, "duplicate H1 with middot separator:\n{rich_md}");

    let blob_html = r#"<html><body><main><textarea id="read-only-cursor-text-area">const x: number = 42;</textarea></main></body></html>"#;
    let blob_md = warkdown::html_to_markdown(blob_html, "https://github.com/org/repo/blob/main/src/index.ts", false, true, false);
    assert!(blob_md.contains("```typescript\nconst x: number = 42;\n```"), "lang not inferred from URL:\n{blob_md}");
}
