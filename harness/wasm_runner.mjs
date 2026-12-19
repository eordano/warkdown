/**
 * JSON-lines batch runner for `warkdown.wasm` used by `harness/compare.py`.
 * Loads `warkdown.wasm` once, executes each request on stdin, and returns
 * results + per-request latency in milliseconds on stdout.
 */

import { readFile } from "node:fs/promises";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";
import { loadWarkdown } from "../js/warkdown.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const wasmPath =
  process.argv[2] ||
  process.env.WARKDOWN_WASM ||
  resolve(here, "../target/wasm32-unknown-unknown/release/warkdown.wasm");

const wasmBytes = await readFile(wasmPath);
const wk = await loadWarkdown(wasmBytes);

const rl = createInterface({ input: process.stdin, crlfDelay: Infinity });
for await (const line of rl) {
  if (!line.trim()) continue;
  const req = JSON.parse(line);
  const body = Buffer.from(req.body_b64, "base64");
  const t0 = performance.now();
  let result;
  if (req.op === "render_page") {
    result = wk.renderPage(new Uint8Array(body), {
      url: req.url,
      content_type: req.content_type,
      fetched_at: req.fetched_at,
      archive_url: req.archive_url || "",
      readability: req.readability !== false,
    });
  } else if (req.op === "readability") {
    result = wk.extractReadability(new Uint8Array(body), {
      baseUrl: req.url,
      keepClasses: Boolean(req.keep_classes),
    });
  } else {
    throw new Error(`unknown op: ${req.op}`);
  }
  const ms = performance.now() - t0;
  process.stdout.write(JSON.stringify({ result, ms }) + "\n");
}
