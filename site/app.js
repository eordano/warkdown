import { loadWarkdown } from "./warkdown.mjs";

const SAMPLES = {
  news: {
    baseUrl: "https://eng.example.com/posts/zero-dep",
    html: `<!doctype html>
<html lang="en">
<head>
  <title>Shipping a Zero-Dependency HTML Engine &#x2d; Engineering Blog</title>
  <script type="application/ld+json">
  {"@type":"Article","headline":"Shipping a Zero-Dependency HTML Engine &#x2d; Engineering Blog","author":{"name":"Elena Ruiz"},"datePublished":"2026-12-18"}
  </script>
</head>
<body>
  <header><nav><a href="/">Home</a> <a href="/archive">Archive</a> <a href="/rss.xml">RSS</a></nav></header>
  <div class="cookie-consent"><p>We use 142 partners to personalize ads and measure traffic.</p><button>Accept all</button></div>
  <main>
    <article>
      <h1>Shipping a Zero-Dependency HTML Engine</h1>
      <p>
        Replacing a multi-runtime scraping stack with a single flat-arena Rust binary eliminates
        cold-start latency and per-node heap churn. Instead of launching Python, BeautifulSoup,
        and a Node.js Readability subprocess for every fetched URL, one 44-byte Copy node arena
        handles parsing, scoring, cleaning, and Markdown output in a single pass.
      </p>
      <p>
        Across 100 random web pages, the native pipeline runs 37.4x faster than the Node.js
        Readability stack, while the 116 KiB gzipped WebAssembly build runs 15.8x faster directly
        inside V8 with byte-for-byte identical output.
      </p>
      <p>
        Relative links like <a href="/docs/architecture">the arena layout notes</a> and images
        resolve per RFC 3986 against the document base URL, while boilerplate navigation,
        cookie banners, and hidden screen-reader labels are stripped automatically.
      </p>
      <blockquote><p>Memory safety stays strict: the core library compiles with #![deny(unsafe_code)] and caps nesting depth, node count, and attributes per element.</p></blockquote>
    </article>
    <aside class="sidebar"><h3>Trending</h3><ul><li><a href="/1">Unrelated post one</a></li><li><a href="/2">Unrelated post two</a></li></ul></aside>
  </main>
  <footer><p>Copyright 2026 Example Corp</p></footer>
</body>
</html>`,
  },

  modern: {
    baseUrl: "https://docs.example.com/guides/rendering",
    html: `<!doctype html>
<html lang="en">
<head><title>Rendering Pipeline | Docs</title></head>
<body>
  <div class="announcement-bar"><p>Register for the 2026 conference — 40% off early tickets.</p></div>
  <main>
    <h1>Rendering Pipeline <a class="header-anchor" href="#rendering-pipeline">#</a></h1>
    <p>
      Inline KaTeX equations like
      <span class="katex"><math><semantics><annotation encoding="application/x-tex">O(N)</annotation></semantics></math></span>
      and display math normalize straight to clean LaTeX:
    </p>
    <div class="katex-display"><math display="block"><semantics><annotation encoding="application/x-tex">\\text{score}(c) = \\left(b_c + \\sum_{p \\in c} s_p\\right)(1 - \\text{ld}(c))</annotation></semantics></math></div>
    <div class="markdown-alert markdown-alert-warning">
      <p class="markdown-alert-title">Warning</p>
      <p>Hostile HTML inputs can nest elements 10,000 levels deep. Always enforce a tree-depth cap in untrusted WebAssembly sandboxes.</p>
    </div>
    <div class="code-block" data-language="rust">
      <button class="copy-button">Copy</button>
      <pre><code class="language-rust"><span class="line-number">1</span><span class="line">let doc = warkdown::html::parse(raw_html);</span><span class="line-number">2</span><span class="line">let md = warkdown::markdown::convert(&amp;doc, doc.root);</span></code></pre>
    </div>
    <picture>
      <source srcset="/img/pipeline-400.webp 400w, /img/pipeline-1200.webp 1200w" type="image/webp">
      <img src="data:image/svg+xml;base64,PHN2Zz48L3N2Zz4=" alt="Arena pipeline diagram">
    </picture>
  </main>
</body>
</html>`,
  },

  tables: {
    baseUrl: "https://bench.example.com/report",
    html: `<!doctype html>
<html lang="en">
<head><title>Benchmark Summary</title></head>
<body>
  <main>
    <h1>Benchmark Summary</h1>
    <p>Data tables convert cleanly to GitHub-Flavored Markdown with pipe escaping, while single-column layout tables unwrap into plain blocks.</p>
    <table>
      <thead><tr><th>Target</th><th>Format</th><th>Raw</th><th>Gzip</th></tr></thead>
      <tbody>
        <tr><td><code>warkdown</code></td><td>Native ELF | x86_64</td><td>737 KiB</td><td>360 KiB</td></tr>
        <tr><td><code>warkdown.wasm</code></td><td>Core wasm32</td><td>274 KiB</td><td>116 KiB</td></tr>
        <tr><td><code>warkdown.component.wasm</code></td><td>WIT Component</td><td>278 KiB</td><td>117 KiB</td></tr>
      </tbody>
    </table>
    <h2>Build steps</h2>
    <ol>
      <li>Compile library with <code>opt-level = 3</code> and LTO.
        <ul>
          <li>Run <code>wasm-opt -Oz</code> with bulk-memory enabled.</li>
          <li>Embed <code>wit/warkdown.wit</code> via <code>wasm-tools component new</code>.</li>
        </ul>
      </li>
      <li>Verify byte-for-byte parity across native and WebAssembly with <code>nix run github:eordano/warkdown#harness</code>.</li>
    </ol>
  </main>
</body>
</html>`,
  },

  legacy: {
    baseUrl: "https://archive.example.org/1996/notes.html",
    html: `<!-- Unclosed tags, <br><br> paragraphs, entities, hidden spans -->
<TITLE>Field Notes on Early Parsers &mdash; 1996</TITLE>
<BODY>
<H1>Field Notes on Early Parsers</H1>
<P>Early HTML pages routinely omitted closing tags and relied on double line breaks
for paragraph separation.<BR><BR>
Named entities like &ldquo;smart quotes&rdquo;, &copy; 1996, and numeric codes like &#8212;
must decode accurately without corrupting UTF-8.<BR><BR>
<SPAN style="display: none">Hidden SEO spam text must vanish.</SPAN>
<SPAN class="sr-only">Screen-reader only icon label</SPAN>
<UL>
  <LI>Implicitly closed list item one
  <LI>Implicitly closed list item two with <A href="spec.txt">relative link</A>
</UL>
</BODY>`,
  },
};

const CODE_SNIPPETS = {
  cli: `# Fetch a URL or pipe HTML directly to clean Markdown
warkdown https://example.com
curl -s https://example.com | warkdown --max-bytes=32k -o article.md

# Drop-in replacement for readability-cli (file, stdin, or URL)
warkdown readable https://example.com --json

# Archive with Chrome 159 headers, proxy, cookies, or curl-impersonate
warkdown page https://example.com ./out --proxy socks5://127.0.0.1:1080 \\
  --browser-profile chrome -H "Accept-Language: en-US,en;q=0.9"`,

  standalone: `# Self-contained binary: zero external tools on PATH (built-in HTTP/1.1 + rustls TLS 1.3 + SOCKS5h + gzip)
env -i SSL_CERT_FILE=/etc/ssl/certs/ca-bundle.crt \\
  warkdown-standalone https://example.com --front-matter

# Archive through a SOCKS5h proxy with custom CA bundle
warkdown-standalone page https://example.com ./out --proxy socks5://127.0.0.1:1080 \\
  --ca-cert /etc/ssl/certs/ca-bundle.crt`,

  wasm: `import { loadWarkdown, createWarkdownWorker } from "./warkdown.mjs";

// Main thread (sync, typed via warkdown.d.mts)
const wk = await loadWarkdown("./warkdown.wasm");
const md = wk.htmlToMarkdown(html, { baseUrl: "https://example.com/post" });
const { markdown, meta } = wk.renderPage(htmlBytesOrString, {
  url: "https://example.com/post",
  content_type: "text/html; charset=utf-8",
});

// Off the main thread in a Web Worker (optional zero-copy transfer & AbortSignal)
const worker = await createWarkdownWorker();
const offThreadMd = await worker.htmlToMarkdown(htmlBytes, { baseUrl: "https://example.com/post" }, { transfer: true });
worker.terminate();`,

  wit: `# Invoke the WebAssembly Component (package warkdown:html@0.1.0) in Wasmtime
wasmtime run --invoke \\
  'html-to-markdown([60,104,49,62,72,105,60,47,104,49,62], {base-url: "https://example.com", use-readability: false, strip-chrome: true, add-title-heading: false})' \\
  warkdown.component.wasm`,

  nix: `# Run directly from GitHub via Nix Flakes (no clone or install needed)
nix run github:eordano/warkdown -- https://example.com
curl -s https://example.com | nix run github:eordano/warkdown

# Run the self-contained HTTPS binary directly from GitHub
nix run github:eordano/warkdown#standalone -- https://example.com --front-matter

# Build native CLI, standalone binary, WASM + WIT Component, or static site
nix build github:eordano/warkdown
nix build github:eordano/warkdown#standalone
nix build github:eordano/warkdown#wasm
nix build github:eordano/warkdown#site

# Run differential validation against Python + BS4 + markdownify + readability-cli
nix run github:eordano/warkdown#harness`,
};

const $ = (id) => document.getElementById(id);
const elHtml = $("html-input"), elOut = $("md-output"), elOutLabel = $("output-label");
const elBase = $("base-url"), elChecks = $("md-checks"), elFile = $("file-input");
const elOptRd = $("opt-readability"), elOptChrome = $("opt-chrome"), elOptTitle = $("opt-title");
const elBench = $("btn-bench"), elBenchOut = $("bench-result"), elCode = $("code-snippet");
const stStatus = $("stat-status"), stLed = $("stat-led"), stInit = $("stat-init");
const stRun = $("stat-run"), stRend = $("stat-rendition"), stIn = $("stat-in-bytes");
const stOut = $("stat-out-bytes"), stMem = $("stat-mem");

const encoder = new TextEncoder();
let wk = null, currentMode = "page", lastOutput = "", lastExt = "md";

const fmtUs = (us) => (us < 1000 ? `${us.toFixed(0)} µs` : `${(us / 1000).toFixed(2)} ms`);
const fmtBytes = (n) => (n < 1024 ? `${n} B` : `${(n / 1024).toFixed(1)} KiB`);

// Automated light/dark mode (follows prefers-color-scheme in "auto", with optional manual override)
const THEMES = ["auto", "light", "dark"];
const elThemeBtn = $("btn-theme"), elThemeLabel = $("theme-label");
const applyTheme = (mode) => {
  if (mode === "auto") {
    delete document.documentElement.dataset.theme;
    localStorage.removeItem("warkdown-theme");
  } else {
    document.documentElement.dataset.theme = mode;
    localStorage.setItem("warkdown-theme", mode);
  }
  elThemeLabel.textContent = mode;
  elThemeBtn.setAttribute("aria-label", `Theme: ${mode}`);
};
applyTheme(localStorage.getItem("warkdown-theme") || "auto");
elThemeBtn.addEventListener("click", () => {
  const cur = elThemeLabel.textContent;
  applyTheme(THEMES[(THEMES.indexOf(cur) + 1) % THEMES.length]);
});

function execMode(input, baseUrl, mode, withTime) {
  if (mode === "page") {
    const opts = { url: baseUrl, content_type: "text/html; charset=utf-8" };
    if (withTime) opts.fetched_at = new Date().toISOString().slice(0, 19) + "Z";
    return wk.renderPage(input, opts);
  }
  if (mode === "md") {
    return wk.htmlToMarkdown(input, {
      baseUrl,
      readability: elOptRd.checked,
      stripChrome: elOptChrome.checked,
      addTitle: elOptTitle.checked,
    });
  }
  return mode === "readable-json"
    ? wk.extractReadability(input, { baseUrl, keepClasses: false })
    : wk.extractReadabilityHtml(input, { baseUrl, keepClasses: false });
}

function runConvert() {
  elChecks.style.display = currentMode === "md" ? "flex" : "none";
  if (!wk) return;

  const html = elHtml.value, baseUrl = elBase.value.trim(), mode = currentMode;
  const inBytes = encoder.encode(html).byteLength;
  elBenchOut.hidden = true;

  const t0 = performance.now();
  let output = "", rendition = mode;
  try {
    const res = execMode(html, baseUrl, mode, true);
    if (mode === "page") {
      output = res.markdown || "";
      rendition = res.meta?.rendition || "page";
      elOutLabel.textContent = "Page Markdown + Front Matter";
      lastExt = "md";
    } else if (mode === "md") {
      output = res;
      rendition = elOptRd.checked ? "readability/md" : "clean/md";
      elOutLabel.textContent = "Rendered Markdown";
      lastExt = "md";
    } else if (mode === "readable-json") {
      output = JSON.stringify(res, null, 2);
      elOutLabel.textContent = "Readability JSON";
      lastExt = "json";
    } else {
      output = res;
      elOutLabel.textContent = "Readability HTML";
      lastExt = "html";
    }
  } catch (err) {
    output = `Error: ${err instanceof Error ? err.message : String(err)}`;
    rendition = "error";
  }

  const dtUs = (performance.now() - t0) * 1000;
  lastOutput = output;
  elOut.textContent = output;
  stRun.textContent = fmtUs(dtUs);
  stRend.textContent = rendition;
  stIn.textContent = fmtBytes(inBytes);
  stOut.textContent = fmtBytes(encoder.encode(output).byteLength);
  stMem.textContent = `${(wk.memoryBytes() / 1024).toFixed(0)} KiB`;
}

function bindSegGroup(selector, dataKey, ariaAttr, onSelect) {
  const btns = [...document.querySelectorAll(`${selector} .seg-btn`)];
  const activate = (val) => {
    for (const b of btns) {
      const on = b.dataset[dataKey] === val;
      b.classList.toggle("is-active", on);
      b.setAttribute(ariaAttr, on ? "true" : "false");
    }
    onSelect(val);
  };
  btns.forEach((b) => b.addEventListener("click", () => activate(b.dataset[dataKey])));
  return activate;
}

const loadSample = bindSegGroup(".wb-samples", "sample", "aria-selected", (key) => {
  const s = SAMPLES[key];
  if (!s) return;
  elHtml.value = s.html;
  elBase.value = s.baseUrl;
  runConvert();
});
const setMode = bindSegGroup(".wb-modes", "mode", "aria-checked", (mode) => {
  currentMode = mode;
  runConvert();
});
const setCodeTab = bindSegGroup(".code-tabs", "code", "aria-selected", (key) => {
  elCode.textContent = CODE_SNIPPETS[key] || "";
});

[elHtml, elBase].forEach((el) => el.addEventListener("input", runConvert));
[elOptRd, elOptChrome, elOptTitle].forEach((el) => el.addEventListener("change", runConvert));

document.querySelector('label[for="file-input"]')?.addEventListener("keydown", (e) => {
  if (e.key === "Enter" || e.key === " ") { e.preventDefault(); elFile.click(); }
});
const loadFile = async (file) => { if (!file) return; elHtml.value = await file.text(); runConvert(); };
elFile.addEventListener("change", () => loadFile(elFile.files?.[0]).finally(() => { elFile.value = ""; }));
elHtml.addEventListener("dragover", (e) => { e.preventDefault(); elHtml.classList.add("is-dragover"); });
elHtml.addEventListener("dragleave", () => elHtml.classList.remove("is-dragover"));
elHtml.addEventListener("drop", (e) => {
  e.preventDefault();
  elHtml.classList.remove("is-dragover");
  loadFile(e.dataTransfer?.files?.[0]);
});

async function copyText(text, btn) {
  const lbl = btn.querySelector(".btn-text") || btn, prev = lbl.textContent;
  try { await navigator.clipboard.writeText(text); lbl.textContent = "Copied"; }
  catch { lbl.textContent = "Copy failed"; }
  setTimeout(() => { lbl.textContent = prev; }, 1200);
}
$("btn-copy").addEventListener("click", () => copyText(lastOutput, $("btn-copy")));
$("btn-copy-code").addEventListener("click", () => copyText(elCode.textContent || "", $("btn-copy-code")));
$("btn-download").addEventListener("click", () => {
  const a = Object.assign(document.createElement("a"), {
    href: URL.createObjectURL(new Blob([lastOutput], { type: "text/plain;charset=utf-8" })),
    download: `warkdown-output.${lastExt}`,
  });
  a.click();
  URL.revokeObjectURL(a.href);
});

elBench.addEventListener("click", () => {
  if (!wk) return;
  const bytes = encoder.encode(elHtml.value), baseUrl = elBase.value.trim(), mode = currentMode, iters = 100;
  for (let i = 0; i < 5; i++) execMode(bytes, baseUrl, mode, false);
  const times = [], tAll0 = performance.now();
  for (let i = 0; i < iters; i++) {
    const t0 = performance.now();
    execMode(bytes, baseUrl, mode, false);
    times.push((performance.now() - t0) * 1000);
  }
  const totalMs = performance.now() - tAll0;
  times.sort((a, b) => a - b);
  const mibs = ((bytes.byteLength * iters) / 1048576) / (totalMs / 1000);
  elBenchOut.textContent =
    `100× in-browser WASM (${fmtBytes(bytes.byteLength)}, ${mode}): ` +
    `median ${fmtUs(times[times.length >> 1])} · p95 ${fmtUs(times[Math.floor(times.length * 0.95)])} · ` +
    `total ${totalMs.toFixed(1)} ms (${mibs.toFixed(1)} MiB/s) · WASM mem ${(wk.memoryBytes() / 1024).toFixed(0)} KiB`;
  elBenchOut.hidden = false;
});

setCodeTab("cli");
loadSample("news");
setMode("page");

(async () => {
  const t0 = performance.now();
  try {
    wk = await loadWarkdown(await fetch("./warkdown.wasm"));
    const initMs = performance.now() - t0;
    stStatus.textContent = "ready";
    stLed?.classList.add("is-ready");
    stInit.textContent = initMs < 1 ? `${(initMs * 1000).toFixed(0)} µs` : `${initMs.toFixed(2)} ms`;
    elBench.disabled = false;
    runConvert();
  } catch (err) {
    stStatus.textContent = "wasm error";
    stLed?.classList.add("is-error");
    elOut.textContent = `Failed to load ./warkdown.wasm (${err instanceof Error ? err.message : String(err)}).\nServe this directory over HTTP so WebAssembly.instantiateStreaming can load the module.`;
  }
})();
