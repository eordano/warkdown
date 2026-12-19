/** Raw HTML/document input accepted by warkdown. */
export type WarkdownInput = string | Uint8Array | ArrayBuffer;

/** Source accepted by `loadWarkdown()`. */
export type WarkdownSource =
  | Uint8Array
  | ArrayBuffer
  | WebAssembly.Module
  | Response
  | Promise<Response>
  | URL
  | string;

/** Source transferable/serializable to a Web Worker. */
export type WarkdownWorkerWasmSource =
  | string
  | URL
  | Uint8Array
  | ArrayBuffer
  | WebAssembly.Module;

export interface HtmlToMarkdownOptions {
  /** Base URL used to resolve relative links and images (RFC 3986). */
  baseUrl?: string;
  /** Run Mozilla Readability extraction before converting (default: `true`). */
  readability?: boolean;
  /** Strip navigation, aside, header, footer, and clutter chrome (default: `true`). */
  stripChrome?: boolean;
  /** Prepend `# <title>` when missing (default: `false`). */
  addTitle?: boolean;
}

export interface ReadabilityOptions {
  /** Base URL used to resolve relative links and images (RFC 3986). */
  baseUrl?: string;
  /** Preserve `class` attributes in extracted HTML (default: `false`). */
  keepClasses?: boolean;
}

export interface ReadabilityArticle {
  title: string;
  byline: string | null;
  dir: string | null;
  lang: string | null;
  excerpt: string | null;
  siteName: string | null;
  publishedTime: string | null;
  length: number;
  "html-content": string;
  "text-content": string;
}

export interface RenderPageOptions {
  /** Requested URL recorded in YAML front matter and used for link resolution. */
  url?: string;
  /** Final URL after redirects (defaults to `url`). */
  final_url?: string;
  /** HTTP status code (default: `200`). */
  status?: number;
  /** HTTP `Content-Type` header for charset & content classification. */
  content_type?: string;
  /** Whether the fetched raw body was clipped at the fetch limit (default: `false`). */
  clipped?: boolean;
  /** Optional archive URL recorded in YAML front matter. */
  archive_url?: string;
  /** ISO-8601 / RFC 3339 fetch timestamp. */
  fetched_at?: string;
  /** UTF-8 byte bound for the rendered output (default: `2621440` / 2.5 MiB). */
  max_bytes?: number;
  /** Enable Mozilla Readability pass for HTML inputs (default: `true`). */
  readability?: boolean;
}

export type PageKind = "html" | "json" | "markdown" | "text" | "code" | "binary";

export type PageRendition =
  | "readability"
  | "main"
  | "page"
  | "json"
  | "markdown"
  | "text"
  | "code"
  | "binary"
  | "browser"
  | (string & {});

export interface PageMeta {
  title: string;
  source: string;
  final_url: string;
  fetched_at: string;
  http_status: number;
  content_type: string;
  archive: string;
  rendition: PageRendition;
  truncated: boolean;
  source_clipped: boolean;
  kind: PageKind;
  bytes: number;
  raw_bytes: number;
  estimated_tokens: number;
}

export interface RenderPageResult {
  markdown: string;
  meta: PageMeta;
}

/** Synchronous WebAssembly instance returned by `loadWarkdown()`. */
export interface Warkdown {
  htmlToMarkdown(html: WarkdownInput, options?: HtmlToMarkdownOptions): string;
  extractReadability(html: WarkdownInput, options?: ReadabilityOptions): ReadabilityArticle | null;
  extractReadabilityHtml(html: WarkdownInput, options?: ReadabilityOptions): string;
  renderPage(body: WarkdownInput, options?: RenderPageOptions): RenderPageResult;
  /** Current WebAssembly linear memory size in bytes. */
  memoryBytes(): number;
}

/** Minimal `Worker` / `MessagePort` interface accepted by worker helpers. */
export interface WorkerLike {
  postMessage(message: unknown, transfer?: Transferable[]): void;
  addEventListener?(type: string, listener: (ev: any) => void): void;
  removeEventListener?(type: string, listener: (ev: any) => void): void;
  on?(event: string, listener: (...args: any[]) => void): void;
  start?(): void;
  terminate?(): void;
  close?(): void;
}

export interface WarkdownWorkerCallOptions {
  /** Abort the pending promise if triggered before the worker replies. */
  signal?: AbortSignal;
  /** Transfer `ArrayBuffer` (or full-buffer `Uint8Array`) ownership with zero copy. */
  transfer?: boolean;
}

export interface WarkdownWorkerInitOptions {
  /** WASM binary URL, bytes, or compiled `WebAssembly.Module` (default: `./warkdown.wasm`). */
  wasm?: WarkdownWorkerWasmSource;
  /** Custom URL for `warkdown.worker.mjs` (default: sibling `./warkdown.worker.mjs`). */
  workerUrl?: string | URL;
  /** Supply an already-created `Worker` or `MessagePort` instead of spawning one. */
  worker?: WorkerLike;
}

/** Async off-main-thread Web Worker client returned by `createWarkdownWorker()`. */
export interface WarkdownWorkerClient {
  htmlToMarkdown(
    html: WarkdownInput,
    options?: HtmlToMarkdownOptions,
    callOptions?: WarkdownWorkerCallOptions,
  ): Promise<string>;
  extractReadability(
    html: WarkdownInput,
    options?: ReadabilityOptions,
    callOptions?: WarkdownWorkerCallOptions,
  ): Promise<ReadabilityArticle | null>;
  extractReadabilityHtml(
    html: WarkdownInput,
    options?: ReadabilityOptions,
    callOptions?: WarkdownWorkerCallOptions,
  ): Promise<string>;
  renderPage(
    body: WarkdownInput,
    options?: RenderPageOptions,
    callOptions?: WarkdownWorkerCallOptions,
  ): Promise<RenderPageResult>;
  memoryBytes(callOptions?: WarkdownWorkerCallOptions): Promise<number>;
  /** Terminate the worker (or close the port) and reject any in-flight calls. */
  terminate(): void;
}

export function loadWarkdown(source: WarkdownSource): Promise<Warkdown>;

export function connectWarkdownWorker(
  port: WorkerLike,
  wasmSource?: WarkdownWorkerWasmSource,
): Promise<WarkdownWorkerClient>;

export function createWarkdownWorker(
  options?: WarkdownWorkerInitOptions,
): Promise<WarkdownWorkerClient>;
