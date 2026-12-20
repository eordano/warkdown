import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";
import { loadWarkdown, connectWarkdownWorker } from "./warkdown.mjs";
import { attachWarkdownWorker } from "./warkdown.worker.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const wasmPath =
  process.env.WARKDOWN_WASM ||
  resolve(here, "../target/wasm32-unknown-unknown/release/warkdown.wasm");

const wasmBytes = await readFile(wasmPath);
const wk = await loadWarkdown(wasmBytes);

const sampleHtml = `<!doctype html>
<html lang="en">
<head>
  <title>Warkdown WASM Test | Example</title>
  <meta name="author" content="Grace Hopper">
</head>
<body>
  <nav><a href="/">Home</a> <a href="/pricing">Pricing</a></nav>
  <main><article>
    <h1>Warkdown WASM Test</h1>
    <p>This is a full test article running inside WebAssembly with zero external dependencies, verifying that the arena HTML parser, Mozilla Readability extractor, and Markdown converter work identically to native across real-world documents.</p>
    <p>It preserves relative links like <a href="/docs/wasm">WASM docs</a>, fenced code blocks with language hints, nested lists, and GitHub-flavored Markdown tables while stripping navigation chrome, scripts, styles, and hidden elements.</p>
    <p>Furthermore, the compiled wasm32 module stays tiny at around 132 KiB after wasm-opt and requires no wasm-bindgen runtime, no jsdom polyfills, and no Python interpreter whatsoever when deployed in browsers, Node, Deno, or edge workers.</p>
    <pre><code class="language-rust">pub fn hello() { println!("wasm"); }</code></pre>
    <table><tr><th>Lang</th><th>Deps</th></tr><tr><td>Rust</td><td>0</td></tr></table>
  </article></main>
  <footer>Copyright 2026</footer>
</body>
</html>`;

// 1. htmlToMarkdown
const md = wk.htmlToMarkdown(sampleHtml, {
  baseUrl: "https://example.com/blog/test",
  readability: true,
  stripChrome: true,
  addTitle: true,
});
assert.match(md, /^# Warkdown WASM Test\n/);
assert.ok(md.includes("[WASM docs](https://example.com/docs/wasm)"), md);
assert.ok(md.includes('```rust\npub fn hello() { println!("wasm"); }\n```'), md);
assert.ok(md.includes("| Lang | Deps |\n| --- | --- |\n| Rust | 0 |"), md);
assert.ok(!md.includes("Pricing"), md);
assert.ok(!md.includes("Copyright 2026"), md);

// 2. extractReadability (JSON)
const art = wk.extractReadability(sampleHtml, {
  baseUrl: "https://example.com/blog/test",
  keepClasses: true,
});
assert.equal(art.title, "Warkdown WASM Test");
assert.equal(art.byline, "Grace Hopper");
assert.equal(art.lang, "en");
assert.ok(art["html-content"].includes("language-rust"));
assert.ok(!art["text-content"].includes("Pricing"));

// 3. extractReadabilityHtml
const artHtml = wk.extractReadabilityHtml(sampleHtml, {
  baseUrl: "https://example.com/blog/test",
});
assert.ok(artHtml.includes("<title>Warkdown WASM Test</title>"));

// 4. renderPage (full page-markdown pipeline in WASM!)
const rendered = wk.renderPage(sampleHtml, {
  url: "https://example.com/blog/test",
  content_type: "text/html; charset=utf-8",
  fetched_at: "2026-12-19T13:00:00Z",
  archive_url: "https://fetch.example/artifacts/results/99/",
  readability: true,
});
assert.equal(rendered.meta.rendition, "readability");
assert.equal(rendered.meta.http_status, 200);
assert.equal(rendered.meta.truncated, false);
assert.ok(rendered.markdown.startsWith("---\n"));
assert.ok(rendered.markdown.includes('archive: "https://fetch.example/artifacts/results/99/"'));

// 5. Non-HTML content in renderPage (JSON pretty-printing)
const jsonRendered = wk.renderPage('{"ok":true,"count":42}', {
  url: "https://api.example.com/status",
  content_type: "application/json",
  fetched_at: "2026-12-19T13:00:00Z",
});
assert.equal(jsonRendered.meta.rendition, "json");
assert.ok(jsonRendered.markdown.includes('```json\n{\n  "ok": true,\n  "count": 42\n}\n```'));

// 6. Deep nesting inside real WASM stack (2,000 nested <div>s must not trap) + configurable runtime limits
const deepHtml = "<div>".repeat(2000) + "<p>wasm deep leaf</p>" + "</div>".repeat(2000);
const deepMd = wk.htmlToMarkdown(deepHtml, { readability: false, stripChrome: false });
assert.ok(deepMd.includes("wasm deep leaf"));

const limitedPage = wk.renderPage("<html><body>" + "<p>x</p>".repeat(40) + "</body></html>", {
  url: "https://example.com/lim",
  readability: false,
  maxNodes: 15,
});
assert.deepEqual(limitedPage.meta.limits_hit, ["max_nodes"]);

const unlimitedPage = wk.renderPage("<html><body>" + "<p>x</p>".repeat(40) + "</body></html>", {
  url: "https://example.com/lim",
  readability: false,
  maxNodes: 500,
});
assert.equal(unlimitedPage.meta.limits_hit, undefined);

const customMd = wk.htmlToMarkdown("<html><body><p>ok</p></body></html>", {
  readability: false,
  maxNodes: 100,
  maxDepth: 64,
  maxAttrs: 32,
  maxMdDepth: 64,
});
assert.equal(customMd.trim(), "ok");

// 7. Linear memory leak check: 150 iterations on a ~45 KiB HTML doc must not grow linear memory
const para = "<p>Repeated realistic prose paragraph with <a href=\"/x\">relative link</a> and <code>inline_code()</code>, containing well over one hundred and forty characters so Mozilla Readability scoring engages cleanly on every iteration while verifying zero linear-memory leaks in WebAssembly.</p>\n";
const bigHtml = "<!doctype html><html><head><title>Leak Test</title></head><body><main><article>" + para.repeat(350) + "</article></main></body></html>";
for (let i = 0; i < 10; i++) {
  wk.renderPage(bigHtml, { url: "https://example.com/leak", readability: true });
}
const memAfterWarmup = wk.memoryBytes();
for (let i = 0; i < 150; i++) {
  const r = wk.renderPage(bigHtml, { url: "https://example.com/leak", readability: true });
  assert.equal(r.meta.rendition, "readability");
}
const memAfterLoop = wk.memoryBytes();
assert.equal(
  memAfterLoop,
  memAfterWarmup,
  `WASM linear memory grew from ${memAfterWarmup} to ${memAfterLoop} bytes across 150 iterations`
);

// 8. Web Worker RPC protocol over a real MessageChannel (including Transferable + AbortSignal)
const wasmModule = await WebAssembly.compile(wasmBytes);
const { port1, port2 } = new MessageChannel();
const detach = attachWarkdownWorker(port2);
const workerClient = await connectWarkdownWorker(port1, wasmModule);

const wMd = await workerClient.htmlToMarkdown(sampleHtml, {
  baseUrl: "https://example.com/blog/test",
  addTitle: true,
});
assert.equal(wMd, md);

const wArt = await workerClient.extractReadability(sampleHtml, {
  baseUrl: "https://example.com/blog/test",
  keepClasses: true,
});
assert.equal(wArt.title, "Warkdown WASM Test");

const wHtml = await workerClient.extractReadabilityHtml(sampleHtml, {
  baseUrl: "https://example.com/blog/test",
});
assert.ok(wHtml.includes("<title>Warkdown WASM Test</title>"));

const xferBuf = new TextEncoder().encode(sampleHtml).buffer;
const wPage = await workerClient.renderPage(
  xferBuf,
  { url: "https://example.com/blog/test", content_type: "text/html; charset=utf-8" },
  { transfer: true },
);
assert.equal(xferBuf.byteLength, 0, "ArrayBuffer should be neutered after zero-copy transfer");
assert.equal(wPage.meta.rendition, "readability");
assert.ok((await workerClient.memoryBytes()) > 0);

const ac = new AbortController();
ac.abort(new Error("cancelled"));
await assert.rejects(
  () => workerClient.htmlToMarkdown("<p>hi</p>", {}, { signal: ac.signal }),
  /cancelled/,
);

workerClient.terminate();
detach();
port2.close();
await assert.rejects(() => workerClient.memoryBytes(), /terminated/);

console.log(
  `warkdown WASM + Worker tests passed (${wasmBytes.byteLength} bytes wasm binary, stable linear memory ${memAfterLoop} bytes)`
);
