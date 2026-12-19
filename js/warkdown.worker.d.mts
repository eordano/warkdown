import type { WarkdownWorkerWasmSource, WorkerLike } from "./warkdown.mjs";

/**
 * Attach the warkdown RPC handler to a `DedicatedWorkerGlobalScope`,
 * `SharedWorker` `MessagePort`, `MessageChannel` port, or custom worker port.
 * Returns a detach/cleanup function.
 */
export function attachWarkdownWorker(
  port: WorkerLike,
  defaultWasmUrl?: WarkdownWorkerWasmSource,
): () => void;
