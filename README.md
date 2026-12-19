# warkdown

A very fast, zero-dependency Rust HTML5 parser, Mozilla Readability extractor, and Markdown converter. Ships as a native CLI, a self-contained HTTPS binary (`warkdown-standalone`), a `119 KiB` gzipped core WebAssembly module, and a WIT Component (`warkdown:html@0.1.0`).

Replaces `Python + BeautifulSoup + markdownify + readability-cli` (or `linkedom + @mozilla/readability + turndown`) with one memory-safe (`#![deny(unsafe_code)]` core), O(N), flat-arena engine.

Live playground: **https://eordano.github.io/warkdown/**

## Quick Start (Nix Flakes)

```sh
# Convert a URL or piped HTML directly from GitHub
nix run github:eordano/warkdown -- https://example.com
curl -s https://example.com | nix run github:eordano/warkdown

# Self-contained HTTPS binary (zero external binaries)
nix run github:eordano/warkdown#standalone -- https://example.com --front-matter

# Build CLI, standalone, WASM + WIT Component, or static site
nix build github:eordano/warkdown
nix build github:eordano/warkdown#standalone
nix build github:eordano/warkdown#wasm
nix build github:eordano/warkdown#site

# Differential validation vs Python + BS4 + markdownify + readability-cli
nix run github:eordano/warkdown#harness
```

## Artifacts

| Artifact | Target / Purpose | Raw | Gzip | Runtime deps |
|---|---|---:|---:|---|
| `warkdown` | Native CLI (`md`, `readable`, `page`) | 777 KiB | 380 KiB | libc (`curl` only for `page`) |
| `warkdown-standalone` | Self-contained HTTPS/SOCKS5h/gzip CLI | 1.77 MiB | 834 KiB | none (`rustls 0.23` built-in) |
| `warkdown.wasm` | Core WASM + ESM loader + Worker (`js/`) | 282 KiB | 119 KiB | Browser / Node / Deno / Bun |
| `warkdown.component.wasm` | WIT Component (`wit/warkdown.wit`) | 286 KiB | 120 KiB | Wasmtime / any Component host |
| `warkdown-site` | Static interactive WASM showcase page | ~310 KiB | ~128 KiB | any static HTTP server |

Release tarballs and WASM bundles ship with `SHA256SUMS.txt` and SLSA build provenance attestations (`gh attestation verify <artifact> --repo eordano/warkdown`), published as GitHub Immutable Releases.

## Measured Performance

Measured on a subset of the internet (100 random pages) on single-core i9 13th generation Intel against Node.js `linkedom + @mozilla/readability + turndown`:

- **Total runtime**: Native `page::render` takes **2.7%** of Node.js time (**37.4×**); Core WASM **6.3%** (**15.8×**); Native CLI (100 spawns) **5.0%** (**20.0×**).
- **Cold startup**: Native CLI starts **372×** faster and Core WASM initializes **59×** faster than Node.js.

| Engine | Bootstrap | Median | p90 | Max | Total (100 docs) | Throughput | Speedup |
|---|---:|---:|---:|---:|---:|---:|---:|
| Native `html::parse` | — | `106.4 µs` | `522.6 µs` | `979.2 µs` | `19.1 ms` | `882.9 MiB/s` | — |
| Native `page::render` | — | `435.3 µs` | `1,517.6 µs` | `5,106.1 µs` | `69.8 ms` | `241.1 MiB/s` | **37.4×** |
| Native CLI (100 spawns) | `323.1 µs` | `988.8 µs` | `2,659.0 µs` | `5,906.7 µs` | `130.7 ms` | `128.8 MiB/s` | **20.0×** |
| Core WASM (Node.js) | `2,040.6 µs` | `820.2 µs` | `4,534.5 µs` | `13,077.8 µs` | `165.4 ms` | `101.8 MiB/s` | **15.8×** |
| Node.js `linkedom` + `Readability` + `turndown` | `120,142.9 µs` | `13,136.3 µs` | `62,624.1 µs` | `317,597.0 µs` | `2,614.9 ms` | `6.4 MiB/s` | 1× |

- **Heap allocs**: median `122` (`705 KiB`), p90 `342`, max `1,163`; **WASM linear mem peak**: `9.6 MiB`.
- **Parity**: `100/100` byte-identical `Native == WASM`; `100/100` non-empty (`94/100` JS); median Word F1 `0.993`.

### Micro-benchmarks & Local CLI Comparisons

In-process latency and heap allocations (`cargo run --release --example bench_us`, single-core i9 13th generation Intel):

| Fixture | Input → Output | Mode | Total median | `html::parse` | Heap allocs |
|---|---:|---|---:|---:|---:|
| `01-install-guide` | 1.0 KiB → 0.6 KiB | `main` | `6.7 µs` | `1.9 µs` | 53 (`14.6 KiB`) |
| `11-modern-2026-docs` | 1.6 KiB → 0.7 KiB | `main` | `8.5 µs` | `2.1 µs` | 52 (`14.6 KiB`) |
| `02-news-article` | 3.6 KiB → 1.7 KiB | `readability` | `17.1 µs` | `3.8 µs` | 64 (`27.7 KiB`) |
| `large-44k-article` | 50.2 KiB → 46.0 KiB | `readability` | `281.7 µs` | `42.4 µs` | 43 (`377 KiB`) |
| `huge-460k-article` | 500.2 KiB → 457.3 KiB | `readability` | `3,002.3 µs` | `415.4 µs` | 46 (`3.63 MiB`) |

Direct local CLI comparisons (wall-clock median including process spawn):

- **vs. Python + BeautifulSoup + `markdownify` + `readability-cli`** (`nix run .#harness`, 11-fixture corpus): `3,138 ms` reference vs. `11 ms` `warkdown` native (**285× faster**) and `9.0 ms` Core WASM (**350× faster**), `11/11` passing (`0.979` avg Word F1, `11/11` byte-identical Native == WASM).
- **vs. `pandoc -f html -t gfm`** (median of 15 runs):
  - `51 KiB` HTML: `1.13 ms` `warkdown` (`0.89 ms` `--no-readability`) vs. `82.16 ms` `pandoc` (**73×–92× faster**).
  - `512 KiB` HTML: `5.99 ms` `warkdown` (`4.15 ms` `--no-readability`) vs. `554.73 ms` `pandoc` (**93×–134× faster**).

## Comparison with Popular Tools & Custom Frameworks

| Tool / Stack | Runtime & Packaging | Main-Content Extraction | 2025–2026 Web Passes | JS Rendering / Crawling | Browser / WASM | Best Fit |
|---|---|---|---|---|---|---|
| **`warkdown`** | Rust (0 core deps), 777 KiB CLI, standalone HTTPS binary, 119 KiB gzip WASM + WIT + Worker | Built-in Readability + `<main>`/page fallback | KaTeX/MathJax, Shiki gutters/copy UI, callouts, lazy images, JSON-LD, guarded clutter | Static HTML (or feed rendered HTML via stdin/API) | Core WASM, TS + Worker, WIT Component | Ultra-fast local CLI, embedded Rust/WASM/Worker pipelines, zero-runtime deployments |
| **Defuddle** (`kepano/defuddle`) | TypeScript (Node.js / browser / CLI / `defuddle.md`) | Modern Readability successor (forgiving heuristics) | Math, callouts, schema.org, footnotes, YouTube transcripts | Static DOM (or live browser DOM in extensions) | Browser JS (requires DOM) | Obsidian / browser clippers, JS/TS ecosystems, rich site-specific extractors |
| **Mozilla Readability + Turndown** (`linkedom` / `jsdom`) | Node.js / Browser JS | Classic Firefox Reader View | Manual plugins needed | Static DOM (unless paired with browser) | Browser JS | Existing Node/browser stacks needing Mozilla's exact JS implementation |
| **Python + BS4 + `markdownify` + `readability-cli`** | Python + Node.js subprocesses | Readability via Node CLI | Manual glue code | Static HTML | No | Legacy scripts being migrated; heavy startup & multi-runtime footprint (`285×` slower in harness) |
| **Trafilatura** | Python (`lxml`) | Strong text-density & structural heuristics | Metadata, dates, comments, deduplication | Built-in crawler/sitemaps (static HTML) | No | Python NLP/corpus pipelines and research-grade web archiving |
| **MarkItDown** (`microsoft/markitdown`) | Python | Basic HTML conversion (focus is multi-format) | Document converters (PDF, Office, audio, HTML) | No | No | Mixed document ingestion (PDF/DOCX/PPTX/XLSX + HTML) into LLM pipelines |
| **Pandoc** (`-f html -t gfm`) | Haskell binary | None (converts full document) | Rich markup AST across 40+ formats | No | No | High-fidelity multi-format publishing conversions, not web-article extraction |
| **Rust HTML→MD crates** (`htmd`, `fast_html2md`) | Rust library / FFI bindings | None (tag-to-Markdown conversion only) | Basic tag skipping | No | Crate-level WASM | Bulk HTML-fragment translation inside Rust/Python/Elixir when extraction is already done |
| **Crawl4AI / Firecrawl / Jina Reader** | Python + Playwright / hosted cloud APIs / browser fleets | Built-in LLM-ready cleaning & structured extraction | Dynamic SPA content, screenshots, site maps | Full headless browser rendering & multi-page crawling | API / server-side | JS-heavy SPAs, authenticated flows, anti-bot walls, and whole-site crawling |

### When to use what

- **Use `warkdown`** when you already have HTML (or can fetch it over HTTP/curl/SOCKS5) and want deterministic, sub-millisecond extraction + Markdown in a single binary, Rust library, browser Web Worker, or WIT Component with zero runtime dependencies.
- **Pair `warkdown` with Playwright / Crawl4AI / Firecrawl** for client-side JavaScript SPAs: render the DOM in a headless browser only when the static HTML is an empty shell, then pipe the rendered DOM into `warkdown`.
- **Use MarkItDown or Pandoc** when your inputs are mostly PDFs, Office files, LaTeX, or cross-format publishing documents rather than cluttered web pages.
- **Use Defuddle or Trafilatura** when you want an established TypeScript or Python library with site-specific extractors (e.g., YouTube transcripts, sitemaps, corpus deduplication) and do not need native/WASM speed or zero-dependency packaging.

## Capabilities

- **Flat-arena DOM**: 44 B `Copy` nodes (`OptNode`), 20 B attrs, 8 B interned atoms, contiguous `text_buf`, O(1)-space traversal; hard caps: depth `2,560`, nodes `2,500,000`, attrs `1,280`/element.
- **Readability & 2026 web**: `isProbablyReaderable`, JSON-LD (`@graph` + entity decoding), single-pass scoring & batch link density, KaTeX/MathJax (`$...$` / `$$...$$`), Shiki/Prism gutter & copy-button stripping, GitHub/Obsidian/Docusaurus/MkDocs callouts, lazy `<picture>`/`srcset`, heading permalink stripping, guarded clutter removal, form-only safeguard.
- **Page pipeline**: BOM/`Content-Type`/`<meta charset>` decoding (UTF-8, UTF-16, Windows-1252, ISO-8859-1), HTML/JSON/Markdown/code/binary classification, YAML front matter, token estimate, UTF-8 byte-bounded truncation with open-fence closure.
- **HTTP & standalone**: Chrome 159 / Firefox 155 / minimal / none profiles, `-H`/`-A`/`-e`/`-b`, `curl`/`curl-impersonate` passthrough (`--curl-bin`, `--curl-arg`, `-- ...`), or built-in HTTP/1.1 + `rustls 0.23` + SOCKS5h + HTTP CONNECT + gzip/deflate in `warkdown-standalone`.

## Usage

### CLI & Standalone

Symlinking `warkdown` as `page-markdown` or `readable` dispatches via `argv[0]`.

```sh
warkdown https://example.com
warkdown https://example.com --max-bytes=32k -o article.md
curl -s https://example.com | warkdown
warkdown readable https://example.com --json

warkdown page https://example.com ./out --proxy socks5://127.0.0.1:1080 \
  --browser-profile chrome -H "Accept-Language: en-US,en;q=0.9" -b cookies.txt

warkdown page https://example.com ./out --curl-bin curl_chrome116 --browser-profile none

# Zero external binaries on $PATH
env -i SSL_CERT_FILE=/etc/ssl/certs/ca-bundle.crt \
  warkdown-standalone https://example.com --front-matter
warkdown-standalone page https://example.com ./out --proxy socks5://127.0.0.1:1080 \
  --ca-cert /etc/ssl/certs/ca-bundle.crt
```

### Core WebAssembly, TypeScript & Web Worker

Ships with strict TypeScript declarations (`js/warkdown.d.mts`, `js/warkdown.worker.d.mts`) and a zero-dependency Web Worker runtime (`js/warkdown.worker.mjs`):

```ts
import { loadWarkdown, createWarkdownWorker } from "./warkdown.mjs";

// Main thread (sync)
const wk = await loadWarkdown("./warkdown.wasm");
const md = wk.htmlToMarkdown(html, { baseUrl: "https://example.com/post", readability: true });
const article = wk.extractReadability(html, { baseUrl: "https://example.com/post" });
const { markdown, meta } = wk.renderPage(bytesOrStr, { url: "https://example.com/post", content_type: "text/html; charset=utf-8" });

// Web Worker (off main thread, optional zero-copy ArrayBuffer transfer & AbortSignal)
const worker = await createWarkdownWorker();
const workerMd = await worker.htmlToMarkdown(htmlBytes, { baseUrl: "https://example.com/post" }, { transfer: true });
worker.terminate();
```

```sh
wasmtime run --invoke \
  'html-to-markdown([60,104,49,62,72,105,60,47,104,49,62], {base-url: "https://example.com", use-readability: false, strip-chrome: true, add-title-heading: false})' \
  warkdown.component.wasm
```

## Build, Test & Static Hosting

```sh
cargo test && cargo test --manifest-path standalone/Cargo.toml
cargo run --release --example bench_us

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

## License

MIT — see [LICENSE](LICENSE).
