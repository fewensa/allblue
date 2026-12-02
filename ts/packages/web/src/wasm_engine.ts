import {
  InternalError,
  InvalidArgumentError,
  writeModes,
  type ConnectionState,
  type WriteMode,
} from "@allbluex/core";

export const WASM_ABI_VERSION = 1;

const CONNECTION_STATES: readonly ConnectionState[] = [
  "connecting",
  "connected",
  "disconnecting",
  "disconnected",
];

export interface WasmExports {
  readonly memory: WebAssembly.Memory;
  allblue_wasm_abi_version(): number;
  allblue_wasm_alloc(len: number): number;
  allblue_wasm_dealloc(ptr: number, len: number): void;
  allblue_wasm_engine_new(ringCapacity: number, writeMode: number): number;
  allblue_wasm_engine_free(engine: number): void;
  allblue_wasm_set_override_chunk_size(engine: number, overrideChunkSize: number): void;
  allblue_wasm_set_write_ready(engine: number, ready: number): void;
  allblue_wasm_set_max_packet_size(engine: number, maxPacketSize: number): void;
  allblue_wasm_set_disconnected(engine: number): void;
  allblue_wasm_state(engine: number): number;
  allblue_wasm_push_inbound_data(engine: number, ptr: number, len: number): void;
  allblue_wasm_push_flow_control(engine: number, ptr: number, len: number): void;
  allblue_wasm_configure_custom_flow(engine: number, initialCredits: number, initialMtu: number): void;
  allblue_wasm_clear_custom_flow(engine: number): void;
  allblue_wasm_apply_custom_flow_delta(engine: number, creditDelta: number, newMtu: number): void;
  allblue_wasm_plan_next_write_slice(
    engine: number,
    totalPayloadLen: number,
    currentOffset: number,
    modeOverride: number,
    outStart: number,
    outEnd: number,
  ): number;
  allblue_wasm_consume_write_slice(engine: number): void;
  allblue_wasm_refund_write_credit(engine: number): number;
  allblue_wasm_try_read(engine: number, outPtr: number, outCap: number): number;
  allblue_wasm_clear_read_buffer(engine: number): void;
  allblue_wasm_buffered_len(engine: number): number;
  allblue_wasm_dropped_inbound_bytes(engine: number): bigint;
  allblue_wasm_open_watcher(engine: number, capacity: number): number;
  allblue_wasm_watcher_try_read(
    engine: number,
    watcherId: number,
    outPtr: number,
    outCap: number,
  ): number;
  allblue_wasm_watcher_buffered_len(engine: number, watcherId: number): number;
  allblue_wasm_close_watcher(engine: number, watcherId: number): void;
}

const REQUIRED_FUNCTIONS: readonly (Exclude<keyof WasmExports, "memory">)[] = [
  "allblue_wasm_abi_version",
  "allblue_wasm_alloc",
  "allblue_wasm_dealloc",
  "allblue_wasm_engine_new",
  "allblue_wasm_engine_free",
  "allblue_wasm_set_override_chunk_size",
  "allblue_wasm_set_write_ready",
  "allblue_wasm_set_max_packet_size",
  "allblue_wasm_set_disconnected",
  "allblue_wasm_state",
  "allblue_wasm_push_inbound_data",
  "allblue_wasm_push_flow_control",
  "allblue_wasm_configure_custom_flow",
  "allblue_wasm_clear_custom_flow",
  "allblue_wasm_apply_custom_flow_delta",
  "allblue_wasm_plan_next_write_slice",
  "allblue_wasm_consume_write_slice",
  "allblue_wasm_refund_write_credit",
  "allblue_wasm_try_read",
  "allblue_wasm_clear_read_buffer",
  "allblue_wasm_buffered_len",
  "allblue_wasm_dropped_inbound_bytes",
  "allblue_wasm_open_watcher",
  "allblue_wasm_watcher_try_read",
  "allblue_wasm_watcher_buffered_len",
  "allblue_wasm_close_watcher",
];

export type WasmWriteStep =
  | { readonly kind: "done" }
  | { readonly kind: "send-slice"; readonly start: number; readonly end: number }
  | { readonly kind: "wait-backpressure" }
  | { readonly kind: "wait-credit" }
  | { readonly kind: "error"; readonly status: number };

export type WasmSource =
  | BufferSource
  | WebAssembly.Module
  | Response
  | URL
  | string
  | (() => Promise<BufferSource | WebAssembly.Module | Response>);

export interface WasmRuntime {
  readonly exports: WasmExports;
  createEngine(ringCapacity?: number, writeMode?: WriteMode | number): WasmChannelEngine;
}

interface EngineCleanupToken {
  readonly exports: WasmExports;
  enginePtr: number;
  scratchPtr: number;
  readonly scratchSize: number;
}

const engineFinalizer = new FinalizationRegistry<EngineCleanupToken>(token => {
  if (token.scratchPtr !== 0) {
    token.exports.allblue_wasm_dealloc(token.scratchPtr, token.scratchSize);
    token.scratchPtr = 0;
  }
  if (token.enginePtr !== 0) {
    token.exports.allblue_wasm_engine_free(token.enginePtr);
    token.enginePtr = 0;
  }
});

let configuredSource: WasmSource | undefined;
let cachedRuntimePromise: Promise<WasmRuntime> | undefined;

export function configureWasm(source: WasmSource): void {
  configuredSource = source;
  cachedRuntimePromise = undefined;
}

export function resetWasmRuntime(): void {
  configuredSource = undefined;
  cachedRuntimePromise = undefined;
}

function validateExports(raw: WebAssembly.Exports): WasmExports {
  if (!(raw.memory instanceof WebAssembly.Memory)) {
    throw new InternalError("allblue_wasm.wasm is missing exported linear memory");
  }
  for (const name of REQUIRED_FUNCTIONS) {
    if (typeof raw[name] !== "function") {
      throw new InternalError(`allblue_wasm.wasm is missing required export ${name}`);
    }
  }
  const wasmExports = raw as unknown as WasmExports;
  const abi = wasmExports.allblue_wasm_abi_version();
  if (abi !== WASM_ABI_VERSION) {
    throw new InternalError(
      `Unsupported allblue_wasm ABI version ${abi}; expected ${WASM_ABI_VERSION}`,
    );
  }
  return wasmExports;
}

async function instantiateFromSource(source: WasmSource): Promise<WebAssembly.Instance> {
  const resolved = typeof source === "function" ? await source() : source;
  if (resolved instanceof WebAssembly.Module) {
    return WebAssembly.instantiate(resolved, {});
  }
  if (typeof Response !== "undefined" && resolved instanceof Response) {
    if (typeof WebAssembly.instantiateStreaming === "function") {
      try {
        const result = await WebAssembly.instantiateStreaming(resolved.clone(), {});
        return result.instance;
      } catch {
        // Fallback for responses served without application/wasm MIME type.
      }
    }
    const bytes = await resolved.arrayBuffer();
    const result = await WebAssembly.instantiate(bytes, {});
    return result.instance;
  }
  if (typeof resolved === "string" || resolved instanceof URL) {
    if (typeof fetch !== "function") {
      throw new InternalError("fetch is unavailable; provide WASM bytes via configureWasm()");
    }
    const response = await fetch(resolved);
    if (!response.ok) {
      throw new InternalError(`Failed to fetch allblue_wasm.wasm: HTTP ${response.status}`);
    }
    return instantiateFromSource(response);
  }
  const result = await WebAssembly.instantiate(resolved, {});
  return result.instance;
}

function defaultWasmSource(): WasmSource {
  const globalOverride = (globalThis as Record<string, unknown>).__ALLBLUE_WASM_SOURCE__ as
    | WasmSource
    | undefined;
  if (globalOverride !== undefined) {
    return globalOverride;
  }
  return "/allblue_wasm.wasm";
}

export async function loadWasmRuntime(source?: WasmSource): Promise<WasmRuntime> {
  if (source !== undefined) {
    const instance = await instantiateFromSource(source);
    const wasmExports = validateExports(instance.exports);
    return {
      exports: wasmExports,
      createEngine(ringCapacity = 0, writeMode: WriteMode | number = "default") {
        return new WasmChannelEngine(wasmExports, ringCapacity, writeMode);
      },
    };
  }
  if (!cachedRuntimePromise) {
    cachedRuntimePromise = loadWasmRuntime(configuredSource ?? defaultWasmSource()).catch(err => {
      cachedRuntimePromise = undefined;
      throw err;
    });
  }
  return cachedRuntimePromise;
}

export class WasmChannelEngine {
  private readonly cleanup: EngineCleanupToken;
  private readonly alignedOutStartPtr: number;
  private readonly alignedOutEndPtr: number;
  private freed = false;

  constructor(
    private readonly wasm: WasmExports,
    ringCapacity = 0,
    writeMode: WriteMode | number = "default",
  ) {
    const modeCode = typeof writeMode === "number" ? writeMode : writeModes[writeMode];
    const ptr = wasm.allblue_wasm_engine_new(ringCapacity >>> 0, modeCode | 0);
    if (ptr === 0) {
      throw new InternalError("Failed to allocate WasmChannelEngine");
    }
    // Allocate 16 bytes and align to 4-byte boundary for two wasm32 usize output slots.
    const scratchSize = 16;
    const scratchPtr = wasm.allblue_wasm_alloc(scratchSize);
    if (scratchPtr === 0) {
      wasm.allblue_wasm_engine_free(ptr);
      throw new InternalError("Failed to allocate WASM scratch buffer");
    }
    this.alignedOutStartPtr = (scratchPtr + 3) & ~3;
    this.alignedOutEndPtr = this.alignedOutStartPtr + 4;
    this.cleanup = {
      exports: wasm,
      enginePtr: ptr,
      scratchPtr,
      scratchSize,
    };
    engineFinalizer.register(this, this.cleanup, this);
  }

  get isFreed(): boolean {
    return this.freed;
  }

  private ptr(): number {
    if (this.freed || this.cleanup.enginePtr === 0) {
      throw new InternalError("WasmChannelEngine has been freed");
    }
    return this.cleanup.enginePtr;
  }

  private withInputBuffer(bytes: Uint8Array, fn: (ptr: number, len: number) => void): void {
    const len = bytes.byteLength;
    if (len === 0) {
      fn(0, 0);
      return;
    }
    const bufPtr = this.wasm.allblue_wasm_alloc(len);
    if (bufPtr === 0) {
      throw new InternalError("WASM allocation failed");
    }
    try {
      new Uint8Array(this.wasm.memory.buffer, bufPtr, len).set(bytes);
      fn(bufPtr, len);
    } finally {
      this.wasm.allblue_wasm_dealloc(bufPtr, len);
    }
  }

  private withOutputBuffer(maxBytes: number, fn: (ptr: number, cap: number) => number): Uint8Array {
    if (!Number.isSafeInteger(maxBytes) || maxBytes < 0) {
      throw new InvalidArgumentError("maxBytes must be a non-negative safe integer");
    }
    if (maxBytes === 0) {
      return new Uint8Array(0);
    }
    const bufPtr = this.wasm.allblue_wasm_alloc(maxBytes);
    if (bufPtr === 0) {
      throw new InternalError("WASM allocation failed");
    }
    try {
      const readLen = fn(bufPtr, maxBytes) >>> 0;
      if (readLen === 0) {
        return new Uint8Array(0);
      }
      const copy = new Uint8Array(readLen);
      copy.set(new Uint8Array(this.wasm.memory.buffer, bufPtr, readLen));
      return copy;
    } finally {
      this.wasm.allblue_wasm_dealloc(bufPtr, maxBytes);
    }
  }

  state(): ConnectionState {
    if (this.freed) {
      return "disconnected";
    }
    const raw = this.wasm.allblue_wasm_state(this.ptr());
    return CONNECTION_STATES[raw] ?? "disconnected";
  }

  setMaxPacketSize(maxPacketSize: number): void {
    this.wasm.allblue_wasm_set_max_packet_size(this.ptr(), maxPacketSize >>> 0);
  }

  setOverrideChunkSize(overrideChunkSize: number): void {
    this.wasm.allblue_wasm_set_override_chunk_size(this.ptr(), overrideChunkSize >>> 0);
  }

  setWriteReady(ready: boolean): void {
    this.wasm.allblue_wasm_set_write_ready(this.ptr(), ready ? 1 : 0);
  }

  setDisconnected(): void {
    if (!this.freed) {
      this.wasm.allblue_wasm_set_disconnected(this.ptr());
    }
  }

  pushInboundData(bytes: Uint8Array): void {
    if (this.freed || bytes.byteLength === 0) {
      return;
    }
    const engine = this.ptr();
    this.withInputBuffer(bytes, (ptr, len) => {
      this.wasm.allblue_wasm_push_inbound_data(engine, ptr, len);
    });
  }

  pushFlowControl(bytes: Uint8Array): void {
    if (this.freed || bytes.byteLength === 0) {
      return;
    }
    const engine = this.ptr();
    this.withInputBuffer(bytes, (ptr, len) => {
      this.wasm.allblue_wasm_push_flow_control(engine, ptr, len);
    });
  }

  configureCustomFlow(initialCredits: number, initialMtu = 0): void {
    this.wasm.allblue_wasm_configure_custom_flow(
      this.ptr(),
      initialCredits >>> 0,
      initialMtu >>> 0,
    );
  }

  clearCustomFlow(): void {
    this.wasm.allblue_wasm_clear_custom_flow(this.ptr());
  }

  applyCustomFlowDelta(creditDelta: number, newMtu = 0): void {
    this.wasm.allblue_wasm_apply_custom_flow_delta(this.ptr(), creditDelta | 0, newMtu | 0);
  }

  planNextWriteSlice(
    totalPayloadLen: number,
    currentOffset: number,
    modeOverride: WriteMode | number = "default",
  ): WasmWriteStep {
    const modeCode =
      typeof modeOverride === "number" ? modeOverride : writeModes[modeOverride];
    const tag = this.wasm.allblue_wasm_plan_next_write_slice(
      this.ptr(),
      totalPayloadLen >>> 0,
      currentOffset >>> 0,
      modeCode | 0,
      this.alignedOutStartPtr,
      this.alignedOutEndPtr,
    );
    if (tag === 0) {
      return { kind: "done" };
    }
    if (tag === 1) {
      const view = new DataView(this.wasm.memory.buffer);
      const start = view.getUint32(this.alignedOutStartPtr, true);
      const end = view.getUint32(this.alignedOutEndPtr, true);
      return { kind: "send-slice", start, end };
    }
    if (tag === 2) {
      return { kind: "wait-backpressure" };
    }
    if (tag === 3) {
      return { kind: "wait-credit" };
    }
    return { kind: "error", status: tag };
  }

  consumeWriteSlice(): void {
    if (!this.freed) {
      this.wasm.allblue_wasm_consume_write_slice(this.ptr());
    }
  }

  refundWriteCredit(): boolean {
    if (this.freed) {
      return false;
    }
    return this.wasm.allblue_wasm_refund_write_credit(this.ptr()) !== 0;
  }

  tryRead(maxBytes = 65536): Uint8Array {
    if (this.freed) {
      return new Uint8Array(0);
    }
    const engine = this.ptr();
    return this.withOutputBuffer(maxBytes, (ptr, cap) =>
      this.wasm.allblue_wasm_try_read(engine, ptr, cap),
    );
  }

  clearReadBuffer(): void {
    if (!this.freed) {
      this.wasm.allblue_wasm_clear_read_buffer(this.ptr());
    }
  }

  bufferedLen(): number {
    if (this.freed) {
      return 0;
    }
    return this.wasm.allblue_wasm_buffered_len(this.ptr()) >>> 0;
  }

  droppedInboundBytes(): bigint {
    if (this.freed) {
      return 0n;
    }
    return this.wasm.allblue_wasm_dropped_inbound_bytes(this.ptr());
  }

  openWatcher(capacity = 0): number {
    if (this.freed) {
      return 0;
    }
    return this.wasm.allblue_wasm_open_watcher(this.ptr(), capacity >>> 0) >>> 0;
  }

  watcherTryRead(watcherId: number, maxBytes = 65536): Uint8Array {
    if (this.freed) {
      return new Uint8Array(0);
    }
    const engine = this.ptr();
    return this.withOutputBuffer(maxBytes, (ptr, cap) =>
      this.wasm.allblue_wasm_watcher_try_read(engine, watcherId >>> 0, ptr, cap),
    );
  }

  watcherBufferedLen(watcherId: number): number {
    if (this.freed) {
      return 0;
    }
    return this.wasm.allblue_wasm_watcher_buffered_len(this.ptr(), watcherId >>> 0) >>> 0;
  }

  closeWatcher(watcherId: number): void {
    if (!this.freed && watcherId !== 0) {
      this.wasm.allblue_wasm_close_watcher(this.ptr(), watcherId >>> 0);
    }
  }

  free(): void {
    if (this.freed) {
      return;
    }
    this.freed = true;
    engineFinalizer.unregister(this);
    if (this.cleanup.scratchPtr !== 0) {
      this.wasm.allblue_wasm_dealloc(this.cleanup.scratchPtr, this.cleanup.scratchSize);
      this.cleanup.scratchPtr = 0;
    }
    if (this.cleanup.enginePtr !== 0) {
      this.wasm.allblue_wasm_engine_free(this.cleanup.enginePtr);
      this.cleanup.enginePtr = 0;
    }
  }
}
