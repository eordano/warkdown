#!/usr/bin/env bash
set -euo pipefail

COMPONENT="${1:?usage: test_wit_component.sh <warkdown.component.wasm>}"

echo "[wit-test] validating component schema and bytecode..."
wasm-tools validate --features all "$COMPONENT"
wit_out=$(wasm-tools component wit "$COMPONENT")
grep -q 'interface converter' <<<"$wit_out"
grep -q 'html-to-markdown:' <<<"$wit_out"
grep -q 'extract-readability:' <<<"$wit_out"
grep -q 'extract-readability-html:' <<<"$wit_out"
grep -q 'render-page:' <<<"$wit_out"

to_byte_list() {
  python3 -c 'import sys; print("[" + ",".join(str(b) for b in sys.stdin.buffer.read()) + "]")'
}

echo "[wit-test] invoking html-to-markdown..."
b1=$(printf '<!doctype html><html><head><title>WIT Test</title></head><body><nav>Nav</nav><main><h1>Hello WIT</h1><p>Visit <a href="/docs">docs</a>.</p></main></body></html>' | to_byte_list)
out1=$(wasmtime run --invoke "html-to-markdown($b1, {base-url: \"https://example.com\", use-readability: false, strip-chrome: true, add-title-heading: false})" "$COMPONENT")
grep -q '# Hello WIT' <<<"$out1"
grep -q '\[docs\](https://example.com/docs)' <<<"$out1"
if grep -q 'Nav' <<<"$out1"; then
  echo "FAIL: nav leaked in html-to-markdown: $out1" >&2
  exit 1
fi

echo "[wit-test] invoking extract-readability..."
article_html='<!doctype html><html lang="en"><head><title>WIT Component Article | Site</title><meta name="author" content="Ada"></head><body><nav>Menu</nav><article><h1>WIT Component Article</h1><p>Building a WebAssembly Component Model module with zero Rust crate dependencies keeps binary size tiny while supporting typed WIT records, options, and strings cleanly across hosts.</p><p>Because every returned buffer is freed by cabi_post exports and every input buffer is dropped after lifting, long-lived Wasmtime hosts can invoke this component millions of times without leaking linear memory.</p><p>Arena allocation and single-pass scoring keep execution fast even on large multi-hundred-kilobyte HTML documents with tables, code fences, and deeply nested markup.</p><p>Every single core module runs with unsafe code denied at compile time, capping node counts, attribute counts, and recursion depth so hostile web pages cannot exhaust stack or heap memory.</p><pre><code class="language-rust">fn main() {}</code></pre></article><footer>Footer</footer></body></html>'
b2=$(printf '%s' "$article_html" | to_byte_list)
out2=$(wasmtime run --invoke "extract-readability($b2, {base-url: \"https://example.com/a\", keep-classes: true, check-readerable: true})" "$COMPONENT")
echo "  extract-readability -> ${out2:0:140}..."
grep -q 'title: "WIT Component Article"' <<<"$out2"
grep -qE 'byline: (some\("Ada"\)|"Ada")' <<<"$out2"
grep -qE 'lang: (some\("en"\)|"en")' <<<"$out2"
grep -q 'language-rust' <<<"$out2"

b_short=$(printf '<html><body><p>tiny</p></body></html>' | to_byte_list)
out2_none=$(wasmtime run --invoke "extract-readability($b_short, {base-url: \"https://example.com\", keep-classes: false, check-readerable: true})" "$COMPONENT")
if [ "$out2_none" != "none" ]; then
  echo "FAIL: expected none for non-readerable stub, got: $out2_none" >&2
  exit 1
fi

echo "[wit-test] invoking extract-readability-html..."
out3=$(wasmtime run --invoke "extract-readability-html($b2, {base-url: \"https://example.com/a\", keep-classes: false, check-readerable: false})" "$COMPONENT")
grep -q '<title>WIT Component Article</title>' <<<"$out3"

echo "[wit-test] invoking render-page (HTML)..."
out4=$(wasmtime run --invoke "render-page({url: \"https://example.com/a\", final-url: \"https://example.com/a\", status: 200, content-type: \"text/html; charset=utf-8\", body: $b2, clipped: false, archive-url: \"https://archive.example/1/\", fetched-at: \"2026-12-19T15:00:00Z\", max-bytes: 262144, use-readability: true})" "$COMPONENT")
grep -q 'rendition: "readability"' <<<"$out4"
grep -q 'kind: "html"' <<<"$out4"
grep -q 'truncated: false' <<<"$out4"
grep -q 'title: "WIT Component Article"' <<<"$out4"

echo "[wit-test] invoking render-page (JSON)..."
b_json=$(printf '{"ok":true,"n":7}' | to_byte_list)
out5=$(wasmtime run --invoke "render-page({url: \"https://api.example.com/v1\", final-url: \"https://api.example.com/v1\", status: 200, content-type: \"application/json\", body: $b_json, clipped: false, archive-url: \"\", fetched-at: \"2026-12-19T15:00:00Z\", max-bytes: 262144, use-readability: true})" "$COMPONENT")
grep -q 'rendition: "json"' <<<"$out5"
grep -q 'kind: "json"' <<<"$out5"

echo "[wit-test] ALL WIT component checks passed!"
