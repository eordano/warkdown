/**
 * Zero-dependency WebAssembly loader, JS API, and Web Worker client for `warkdown.wasm`.
 * Works in Browsers, Web Workers, Node.js, Deno, and Bun.
 */

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/**
 * Instantiate warkdown from a `Uint8Array`, `ArrayBuffer`, `WebAssembly.Module`,
 * `Response`, `Promise<Response>`, `URL`, or URL string.
 */
export async function loadWarkdown(source) {
  let resolved = await source;
  if (typeof resolved === "string" || (typeof URL !== "undefined" && resolved instanceof URL)) {
    resolved = await fetch(resolved);
  }

  let instance;
  if (resolved instanceof WebAssembly.Module) {
    instance = await WebAssembly.instantiate(resolved, {});
  } else if (typeof Response !== "undefined" && resolved instanceof Response) {
    if (!resolved.ok) {
      throw new Error(`Failed to fetch warkdown.wasm: HTTP ${resolved.status}`);
    }
    if (WebAssembly.instantiateStreaming) {
      try {
        ({ instance } = await WebAssembly.instantiateStreaming(resolved.clone(), {}));
      } catch {
        const bytes = await resolved.arrayBuffer();
        ({ instance } = await WebAssembly.instantiate(bytes, {}));
      }
    } else {
      const bytes = await resolved.arrayBuffer();
      ({ instance } = await WebAssembly.instantiate(bytes, {}));
    }
  } else {
    ({ instance } = await WebAssembly.instantiate(resolved, {}));
  }

  const exports = instance.exports;
  const memory = exports.memory;

  function withBytes(bytes, fn) {
    const len = bytes.byteLength;
    if (len === 0) {
      return fn(0, 0);
    }
    const ptr = exports.warkdown_alloc(len);
    try {
      new Uint8Array(memory.buffer, ptr, len).set(bytes);
      return fn(ptr, len);
    } finally {
      exports.warkdown_dealloc(ptr, len);
    }
  }

  function toBytes(input) {
    if (input instanceof Uint8Array) return input;
    if (input instanceof ArrayBuffer) return new Uint8Array(input);
    return encoder.encode(String(input ?? ""));
  }

  function readResultString() {
    const ptr = exports.warkdown_result_ptr();
    const len = exports.warkdown_result_len();
    const str = len === 0 ? "" : decoder.decode(new Uint8Array(memory.buffer, ptr, len));
    if (exports.warkdown_result_clear) {
      exports.warkdown_result_clear();
    }
    return str;
  }

  function hasLimitOptions(options) {
    return (
      options.maxNodes !== undefined ||
      options.max_nodes !== undefined ||
      options.maxDepth !== undefined ||
      options.max_depth !== undefined ||
      options.maxAttrs !== undefined ||
      options.max_attrs !== undefined ||
      options.maxMdDepth !== undefined ||
      options.max_md_depth !== undefined
    );
  }

  return {
    htmlToMarkdown(html, options = {}) {
      const htmlBytes = toBytes(html);
      if (hasLimitOptions(options) && exports.warkdown_html_to_markdown_json) {
        const optsBytes = encoder.encode(JSON.stringify(options));
        withBytes(htmlBytes, (hp, hl) =>
          withBytes(optsBytes, (op, ol) => {
            exports.warkdown_html_to_markdown_json(hp, hl, op, ol);
          })
        );
        return readResultString();
      }
      const {
        baseUrl = "",
        readability = true,
        stripChrome = true,
        addTitle = false,
      } = options;
      const flags =
        (readability ? 1 : 0) |
        (stripChrome ? 2 : 0) |
        (addTitle ? 4 : 0);
      const baseBytes = toBytes(baseUrl);
      withBytes(htmlBytes, (hp, hl) =>
        withBytes(baseBytes, (bp, bl) => {
          exports.warkdown_html_to_markdown(hp, hl, bp, bl, flags);
        })
      );
      return readResultString();
    },

    extractReadability(html, options = {}) {
      const htmlBytes = toBytes(html);
      if (hasLimitOptions(options) && exports.warkdown_readability_opts_json) {
        const optsBytes = encoder.encode(JSON.stringify(options));
        withBytes(htmlBytes, (hp, hl) =>
          withBytes(optsBytes, (op, ol) => {
            exports.warkdown_readability_opts_json(hp, hl, op, ol, 0);
          })
        );
        return JSON.parse(readResultString());
      }
      const { baseUrl = "", keepClasses = false } = options;
      const baseBytes = toBytes(baseUrl);
      withBytes(htmlBytes, (hp, hl) =>
        withBytes(baseBytes, (bp, bl) => {
          exports.warkdown_readability_json(hp, hl, bp, bl, keepClasses ? 1 : 0);
        })
      );
      return JSON.parse(readResultString());
    },

    extractReadabilityHtml(html, options = {}) {
      const htmlBytes = toBytes(html);
      if (hasLimitOptions(options) && exports.warkdown_readability_opts_json) {
        const optsBytes = encoder.encode(JSON.stringify(options));
        withBytes(htmlBytes, (hp, hl) =>
          withBytes(optsBytes, (op, ol) => {
            exports.warkdown_readability_opts_json(hp, hl, op, ol, 1);
          })
        );
        return readResultString();
      }
      const { baseUrl = "", keepClasses = false } = options;
      const baseBytes = toBytes(baseUrl);
      withBytes(htmlBytes, (hp, hl) =>
        withBytes(baseBytes, (bp, bl) => {
          exports.warkdown_readability_html(hp, hl, bp, bl, keepClasses ? 1 : 0);
        })
      );
      return readResultString();
    },

    renderPage(body, options = {}) {
      const bodyBytes = toBytes(body);
      const optsBytes = encoder.encode(JSON.stringify(options));
      withBytes(bodyBytes, (bp, bl) =>
        withBytes(optsBytes, (op, ol) => {
          exports.warkdown_render_page_json(bp, bl, op, ol);
        })
      );
      return JSON.parse(readResultString());
    },

    memoryBytes() {
      return memory.buffer.byteLength;
    },
  };
}

function collectTransfer(value, transfer) {
  if (!transfer) return [];
  if (value instanceof ArrayBuffer) return [value];
  if (value instanceof Uint8Array && value.byteOffset === 0 && value.byteLength === value.buffer.byteLength) {
    return [value.buffer];
  }
  return [];
}

/**
 * Connect an async typed client to an existing `Worker` or `MessagePort`
 * running `warkdown.worker.mjs` (or `attachWarkdownWorker`).
 */
export async function connectWarkdownWorker(port, wasmSource) {
  let nextId = 1;
  let closed = false;
  const pending = new Map();

  const onMessage = (ev) => {
    const msg = ev && "data" in ev ? ev.data : ev;
    if (!msg || typeof msg.id !== "number") return;
    const entry = pending.get(msg.id);
    if (!entry) return;
    pending.delete(msg.id);
    entry.cleanup();
    if (msg.ok) {
      entry.resolve(msg.result);
    } else {
      entry.reject(new Error(msg.error || "warkdown worker error"));
    }
  };

  const onError = (ev) => {
    const err = new Error(ev?.message || "warkdown worker failed");
    for (const entry of pending.values()) {
      entry.cleanup();
      entry.reject(err);
    }
    pending.clear();
  };

  if (typeof port.addEventListener === "function") {
    port.addEventListener("message", onMessage);
    port.addEventListener("error", onError);
    if (typeof port.start === "function") port.start();
  } else if (typeof port.on === "function") {
    port.on("message", onMessage);
    port.on("error", onError);
  } else {
    throw new TypeError("connectWarkdownWorker: expected a Worker or MessagePort");
  }

  function call(method, payload, callOptions = {}) {
    if (closed) {
      return Promise.reject(new Error("warkdown worker has been terminated"));
    }
    const { signal, transfer = false } = callOptions;
    if (signal?.aborted) {
      return Promise.reject(signal.reason ?? new Error("Aborted"));
    }
    const id = nextId++;
    return new Promise((resolve, reject) => {
      const onAbort = () => {
        pending.delete(id);
        reject(signal.reason ?? new Error("Aborted"));
      };
      const cleanup = () => {
        if (signal) signal.removeEventListener("abort", onAbort);
      };
      if (signal) signal.addEventListener("abort", onAbort, { once: true });
      pending.set(id, { resolve, reject, cleanup });
      const msg = { id, method, ...payload };
      const xfer = collectTransfer(payload.input, transfer);
      if (xfer.length > 0) {
        port.postMessage(msg, xfer);
      } else {
        port.postMessage(msg);
      }
    });
  }

  if (wasmSource !== undefined) {
    const source =
      typeof URL !== "undefined" && wasmSource instanceof URL
        ? wasmSource.href
        : wasmSource;
    await call("init", { source });
  }

  const terminate = () => {
    if (closed) return;
    closed = true;
    if (typeof port.removeEventListener === "function") {
      port.removeEventListener("message", onMessage);
      port.removeEventListener("error", onError);
    }
    const err = new Error("warkdown worker terminated");
    for (const entry of pending.values()) {
      entry.cleanup();
      entry.reject(err);
    }
    pending.clear();
    if (typeof port.terminate === "function") {
      port.terminate();
    } else if (typeof port.close === "function") {
      port.close();
    }
  };

  const client = {
    htmlToMarkdown(html, options = {}, callOptions) {
      return call("htmlToMarkdown", { input: html, options }, callOptions);
    },
    extractReadability(html, options = {}, callOptions) {
      return call("extractReadability", { input: html, options }, callOptions);
    },
    extractReadabilityHtml(html, options = {}, callOptions) {
      return call("extractReadabilityHtml", { input: html, options }, callOptions);
    },
    renderPage(body, options = {}, callOptions) {
      return call("renderPage", { input: body, options }, callOptions);
    },
    memoryBytes(callOptions) {
      return call("memoryBytes", {}, callOptions);
    },
    terminate,
  };

  if (typeof Symbol !== "undefined" && Symbol.dispose) {
    client[Symbol.dispose] = terminate;
  }
  return client;
}

/**
 * Spawn a module Web Worker running `warkdown.wasm` off the main thread.
 */
export async function createWarkdownWorker(options = {}) {
  const {
    wasm = new URL("./warkdown.wasm", import.meta.url).href,
    workerUrl = new URL("./warkdown.worker.mjs", import.meta.url),
    worker,
  } = options;
  const target = worker ?? new Worker(workerUrl, { type: "module" });
  return connectWarkdownWorker(target, wasm);
}
