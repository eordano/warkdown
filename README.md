# warkdown

A single-binary HTML-to-Markdown converter and main-content extractor written in zero-dependency Rust. It replaces glue stacks like `Python + BeautifulSoup + markdownify + readability-cli`, `linkedom + @mozilla/readability + turndown`, or `pandoc -f html -t gfm` and compiles to a native CLI, a self-contained static binary that can act similarly to `curl`, a 135 KiB gzipped WebAssembly module for browsers, or a WIT Component.

Live playground: **https://eordano.github.io/warkdown/**

https://github.com/user-attachments/assets/9fbfc984-486d-4c61-aefd-abe7d85fe754

```sh
# Fetch a URL or pipe HTML from stdin
warkdown https://example.com
curl -s https://example.com | warkdown

# Run directly from GitHub without installing (Nix Flakes)
nix run github:eordano/warkdown -- https://example.com
```

## Advantages & Uses

**What `warkdown` does well:**

- **One binary, zero core dependencies**: HTML5 tokenizer/tree builder, Mozilla Readability scorer, DOM cleaner, charset decoder, and Markdown emitter live in one flat-arena Rust crate with no external crate dependencies and `#![deny(unsafe_code)]`.
- **LLM, agent, and archival pipelines**: emits optional YAML front matter, token count estimates, and UTF-8 byte-bounded truncation that closes open code fences (`--front-matter --max-bytes=32k`).
- **Modern web cleanup out of the box**: recovers KaTeX, MathJax (`$...$` / `$$...$$`, MediaWiki `alttext`, and unrendered `\(...\)` / `\[...\]`), strips Shiki/Prism line gutters and copy buttons, normalizes GitHub/Obsidian/Docusaurus/MkDocs callouts, resolves lazy `<picture>`/`srcset` images, aligns `rowspan`/`colspan` tables, unwraps spacer layout tables, and removes guarded comment/cookie/sidebar/recirc clutter without discarding real articles.
- **Same engine everywhere**: runs as a Unix CLI (`warkdown`), or as a statically linked, zero-external-dependencies HTTPS/SOCKS5h CLI (`warkdown-standalone`), a browser/Node/Deno/Bun core WASM module with strict TypeScript types and a Web Worker wrapper (`js/`), or a WIT Component (`wit/warkdown.wit`). Native and WASM execution outputs are byte-identical.
- **Bounded on hostile HTML**: configurable hard limits on nesting depth (`2,560`), node count (`2,500,000`), and attributes per element (`1,280`) keep worst-case latency linear and WASM memory bounded.

**When to use something else:**

- **JavaScript-only SPAs or bot walls**: `warkdown` does not execute JavaScript. If a page renders its body client-side, fetch the rendered DOM with Playwright, Crawl4AI, or Firecrawl and pipe the HTML into `warkdown`.
- **Non-HTML documents**: for PDFs, Office files, or audio, use [MarkItDown](https://github.com/microsoft/markitdown) or [Pandoc](https://pandoc.org/).
- **Site-wide crawling or site-specific extractors**: for sitemaps, corpus deduplication, or YouTube transcripts, use [Trafilatura](https://github.com/adbar/trafilatura) or [Defuddle](https://github.com/kepano/defuddle).

## This project could be a prompt

`warkdown` was built on one long session with an AI agent, in ~10 long turns:

1. **Unify the stack**: build a single-binary alternative to `Python + BeautifulSoup + markdownify + readability-cli` in Rust, with zero external dependencies, that also compiles to WebAssembly — call it `warkdown`.
2. **Prove parity first**: create a differential test harness against the reference Python/Node stack to check Word F1, sequence similarity, links, and Native vs. WASM byte equality.
3. **Harden and expose WIT**: audit runtime efficiency and memory safety (`#![deny(unsafe_code)]`, hard caps against hostile DOM bombs) and package it as a WIT WebAssembly component.
4. **Import 2025–2026 web practices**: compare against newer extractors (Defuddle, Trafilatura, modern docs pipelines) and bring in KaTeX/MathJax recovery, code-gutter/copy-button stripping, callouts, lazy images, JSON-LD metadata, and guarded clutter removal.
5. **Handle fetching cleanly**: add realistic browser header profiles (Chrome/Firefox), full `curl`/`curl-impersonate` passthrough, and a `warkdown-standalone` build that embeds TLS/HTTP/SOCKS5h/gzip with no external binaries required.
6. **Fuse and measure in microseconds**: profile startup, heap allocations, and per-stage latency; fuse parsing, Readability scoring, DOM cleanup, and Markdown emission into minimal passes without introducing `unsafe`.
7. **Polish ergonomics and JS/TS integration**: test 20 everyday Unix CLI workflows, guide users on stderr when stdin is an interactive TTY or flags are misused, and ship strict `.d.mts` TypeScript definitions plus a Web Worker client.
8. **Stress-test on thousands of real pages**: run `warkdown` across thousands of real web pages (sample them from my browser history), spawn parallel code-and-output audit passes on low-recall, low-precision, and structural edge cases, and fix every real bug found (chunked editorial layouts, heavy comment fallbacks, non-`<li>` list blocks, `<aside>` articles, XML `<BODY>` tags, `<dd><pre>` fences, spacer layout tables, adjacent inline emphasis, and HTML5 entities).
9. **Package reproducibly**: add Nix, a self-contained static WASM playground, hash-pinned CI workflows, and SLSA-attested immutable GitHub releases.

## Performance

### Real-world corpus & Node.js comparison

Measured on 100 random real-world web pages on a single core (i9 13th generation Intel) against Node.js `linkedom + @mozilla/readability + turndown`:

| Engine | Cold start | Median | p90 | Max | Total (100 docs) | Throughput | Speedup |
|---|---:|---:|---:|---:|---:|---:|---:|
| Native parse | — | `106.4 µs` | `522.6 µs` | `979.2 µs` | `19.1 ms` | `882.9 MiB/s` | — |
| Native parse & render | — | `435.3 µs` | `1,517.6 µs` | `5,106.1 µs` | `69.8 ms` | `241.1 MiB/s` | **37.4×** |
| Native CLI (100 spawns) | `323.1 µs` | `988.8 µs` | `2,659.0 µs` | `5,906.7 µs` | `130.7 ms` | `128.8 MiB/s` | **20.0×** |
| Core WASM (Node.js) | `2,040.6 µs` | `820.2 µs` | `4,534.5 µs` | `13,077.8 µs` | `165.4 ms` | `101.8 MiB/s` | **15.8×** |
| Node.js `linkedom` + `Readability` + `turndown` | `120,142.9 µs` | `13,136.3 µs` | `62,624.1 µs` | `317,597.0 µs` | `2,614.9 ms` | `6.4 MiB/s` | 1× |

- **Large-scale stress check**: across `2,000` archived HTML pages (`359 MiB` across `1,331` unique hosts), 2,000 sequential CLI spawns finish in `8.5 s` (`0` crashes, `p50 = 1.6 ms`, `max = 26.3 ms` on a `5.3 MiB` page, median Word F1 `0.970` against the reference pipeline).
- **WASM footprint**: peak linear memory stays bounded (`9.6 MiB` peak across the 100-page corpus; `2.2 MiB` steady-state in the test loop).

### Micro-benchmarks & local CLI comparisons

Reproduce locally with `cargo run --release --example bench_us` (single-core i9 13th generation Intel):

| Fixture (synthetic) | Input | Output | Total median | `html::parse` | Heap allocs |
|---|---:|---|---:|---:|---:|
| `install-guide` | 1.0 KiB | 0.6 KiB | `13.9 µs` | `3.2 µs` | `14.3 KiB` |
| `modern-2026-docs` | 1.6 KiB | 0.7 KiB | `9.1 µs` | `2.2 µs` | `14.3 KiB` |
| `news-article` | 3.6 KiB | 1.7 KiB | `14.9 µs` | `4.3 µs` | `26.3 KiB`  |
| `large-44k-article` | 50.2 KiB | 46.0 KiB | `231.3 µs` | `45.6 µs` | `321 KiB` |
| `huge-460k-article` | 500.2 KiB | 457.3 KiB | `2,427.9 µs` | `425.9 µs` | `3.08 MiB` |

Wall-clock CLI comparisons (median including process startup):

  * Naive Python + BeautifulSoup + `markdownify` + `readability-cli`: `2,990 ms`
  * `pandoc -f html -t gfm`: `876 ms`
  * `warkdown` native: `12 ms` (241× faster than the naive approach, 72 times faster than pandoc) 
  * WASM `warkdown`: `12.2 ms` (about as fast as native -- most of the work is i/o bound)

## Comparison

| Tool | Runtime | Extract | Crawls / SPA Support | Browser / WASM | Focus |
|---|---|:---|:---|---|---|
| **`warkdown`** | Rust (0 deps) | Yes | No | WASM or WIT | Single binary, full stack rewrite, no dependencies, WASM |
| **Defuddle** | TypeScript | Yes | No | Browser / JS | Modern Readability, Obsidian clipper, YouTube |
| **Readability + Turndown** | Node / JS | Yes | No | Browser / JS | Classic Firefox Reader View
| **Trafilatura** | Python (`lxml`) | Yes | Sitemaps | No | Corpus crawling, metadata, deduplication |
| **MarkItDown** | Python | Basic | No | No | Multi-format docs (PDF, Office, audio, HTML) |
| **Pandoc** | Haskell | No | No | No | Full-doc conversion across 40+ formats
| **`htmd` / `fast_html2md`** | Rust | No | No | Crate | Raw HTML→Markdown library (no Readability) |
| **Crawl4AI / Firecrawl / Jina** | Playwright / API | Yes | Full SPA | Server / API | Headless JS rendering & site-wide crawling |

## Installation & Artifacts

### Prebuilt releases

Download native binaries (`linux-x86_64`, `linux-aarch64`, `macos-aarch64`) and the WASM/TS bundle from [GitHub Releases](https://github.com/eordano/warkdown/releases). Every release ships with `SHA256SUMS.txt` and SLSA provenance attestations published as GitHub Immutable Releases:

```sh
gh attestation verify warkdown-*.tar.gz --repo eordano/warkdown
```

### Nix Flakes

```sh
nix run github:eordano/warkdown -- https://example.com
nix run github:eordano/warkdown#standalone -- https://example.com --front-matter

nix build github:eordano/warkdown             # native CLI
nix build github:eordano/warkdown#standalone  # self-contained HTTPS CLI
nix build github:eordano/warkdown#wasm        # core WASM + WIT Component + TS/Worker
nix build github:eordano/warkdown#site        # static playground
nix run github:eordano/warkdown#harness       # differential validation vs Python/Node
```

### From source (Cargo)

```sh
cargo install --path .
cargo install --path standalone
```

### Artifact sizes

| Artifact | Target / Purpose | Raw | Gzip | Runtime deps |
|---|---|---:|---:|---|
| `warkdown` | Native CLI | 837 KiB | 407 KiB | libc, `curl` |
| `warkdown-standalone` | Static, self-contained CLI | 1.80 MiB | 851 KiB | none |
| `warkdown.wasm` | Core WASM + ESM loader + Worker | 329 KiB | 135 KiB | Browser, Node/Bun |
| `warkdown.component.wasm` | WIT Component | 333 KiB | 136 KiB | Wasmtime, others |

## Usage

### CLI & Standalone

Symlinking `warkdown` as `page-markdown` or `readable` dispatches via `argv[0]`.

```sh
# URL, local file, or stdin
warkdown https://example.com
warkdown article.html --base-url-for-links https://example.com
curl -s https://example.com | warkdown --front-matter --max-bytes=32k -o article.md

# Extract Readability article as HTML or JSON metadata
warkdown readable https://example.com --json

# Full archival page render with browser headers, cookies, proxy, or curl-impersonate
warkdown page https://example.com ./out \
  --proxy socks5://127.0.0.1:1080 \
  --browser-profile chrome \
  -H "Accept-Language: en-US,en;q=0.9" \
  -b cookies.txt

warkdown page https://example.com ./out --curl-bin curl_chrome116 --browser-profile none

# Self-contained HTTPS fetch with empty $PATH (zero external binaries)
env -i SSL_CERT_FILE=/etc/ssl/certs/ca-bundle.crt \
  warkdown-standalone https://example.com --front-matter
```

### WebAssembly, TypeScript & Web Worker

Ships with strict TypeScript declarations (`js/warkdown.d.mts`, `js/warkdown.worker.d.mts`) and a zero-dependency Web Worker runtime (`js/warkdown.worker.mjs`):

```ts
import { loadWarkdown, createWarkdownWorker } from "./warkdown.mjs";

// Main thread (synchronous after load)
const wk = await loadWarkdown("./warkdown.wasm");
const md = wk.htmlToMarkdown(html, { baseUrl: "https://example.com/post", readability: true });
const article = wk.extractReadability(html, { baseUrl: "https://example.com/post" });
const { markdown, meta } = wk.renderPage(bytesOrStr, {
  url: "https://example.com/post",
  content_type: "text/html; charset=utf-8",
});

// Web Worker (off main thread, optional zero-copy ArrayBuffer transfer & AbortSignal)
const worker = await createWarkdownWorker();
const workerMd = await worker.htmlToMarkdown(
  htmlBytes,
  { baseUrl: "https://example.com/post" },
  { transfer: true },
);
worker.terminate();
```

### WIT Component (`wasmtime`)

```sh
wasmtime run --invoke \
  'html-to-markdown([60,104,49,62,72,105,60,47,104,49,62], {base-url: "https://example.com", use-readability: false, strip-chrome: true, add-title-heading: false})' \
  warkdown.component.wasm
```

## Development

```sh
cargo test --workspace
cargo test --manifest-path standalone/Cargo.toml
cargo run --release --example bench_us
```

<details>
<summary>Self-hosting the static WASM playground (NixOS / nginx)</summary>

```sh
nix build .#site -o result-site
python3 -m http.server 8080 --directory result-site
```

```nix
services.nginx.virtualHosts."warkdown.example.com" = {
  forceSSL = true;
  enableACME = true;
  root = "${self.packages.${pkgs.system}.site}";
  locations."= /index.html".extraConfig = ''add_header Cache-Control "no-cache" always;'';
  locations."~ \\.(wasm|mjs|js|css)$".extraConfig = ''add_header Cache-Control "public, max-age=31536000, immutable" always;'';
};
```

</details>

## License

MIT — see [LICENSE](LICENSE).
