/**
 * Zero-dependency Web Worker entrypoint for `warkdown.wasm`.
 *
 * Usage (browser / Vite / Deno):
 *   import { createWarkdownWorker } from "./warkdown.mjs";
 *   const wk = await createWarkdownWorker();
 *   const md = await wk.htmlToMarkdown(html, { baseUrl: "https://example.com" });
 *   wk.terminate();
 */

import { loadWarkdown } from "./warkdown.mjs";

export function attachWarkdownWorker(port, defaultWasmUrl) {
  let instancePromise = null;

  const ensureLoaded = (source) => {
    if (source !== undefined) {
      instancePromise = loadWarkdown(source);
    } else if (!instancePromise) {
      const fallback = defaultWasmUrl ?? new URL("./warkdown.wasm", import.meta.url).href;
      instancePromise = loadWarkdown(fallback);
    }
    return instancePromise;
  };

  const onMessage = async (ev) => {
    const msg = ev && "data" in ev ? ev.data : ev;
    if (!msg || typeof msg.id !== "number") return;
    const { id, method, input, options, source } = msg;
    try {
      let result;
      if (method === "init") {
        await ensureLoaded(source);
        result = true;
      } else {
        const wk = await ensureLoaded();
        if (method === "htmlToMarkdown") {
          result = wk.htmlToMarkdown(input, options);
        } else if (method === "extractReadability") {
          result = wk.extractReadability(input, options);
        } else if (method === "extractReadabilityHtml") {
          result = wk.extractReadabilityHtml(input, options);
        } else if (method === "renderPage") {
          result = wk.renderPage(input, options);
        } else if (method === "memoryBytes") {
          result = wk.memoryBytes();
        } else {
          throw new Error(`Unknown warkdown worker method: ${String(method)}`);
        }
      }
      port.postMessage({ id, ok: true, result });
    } catch (err) {
      port.postMessage({
        id,
        ok: false,
        error: err instanceof Error ? err.message : String(err),
      });
    }
  };

  if (typeof port.addEventListener === "function") {
    port.addEventListener("message", onMessage);
    if (typeof port.start === "function") port.start();
  } else if (typeof port.on === "function") {
    port.on("message", onMessage);
  }

  return () => {
    if (typeof port.removeEventListener === "function") {
      port.removeEventListener("message", onMessage);
    }
  };
}

// Auto-attach when executed directly as a Dedicated Web Worker.
if (
  typeof self !== "undefined" &&
  typeof self.postMessage === "function" &&
  typeof window === "undefined"
) {
  attachWarkdownWorker(self);
}
