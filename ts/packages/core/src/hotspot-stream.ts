import { readable } from "./channel-streams.js";
import type { WifiHotspotState } from "./net.js";

type StateSink = {
  enqueue(state: WifiHotspotState): void;
  close(): void;
  error(reason: unknown): void;
};

/** @internal */
export interface HotspotStateEvents {
  push(state: WifiHotspotState): void;
  finish(): void;
  discard(): void;
  fail(error: unknown): void;
}

const abandoned = typeof FinalizationRegistry === "function"
  ? new FinalizationRegistry<() => void>(release => release()) : undefined;

/** @internal Share cancellable state delivery between the Node and MiniApp hosts. */
export function hotspotStateStream(
  signal: AbortSignal | undefined,
  sessionClosed: () => boolean,
  subscribe: (events: HotspotStateEvents) => () => void,
): ReadableStream<WifiHotspotState> {
  const values: WifiHotspotState[] = [];
  let sink: () => StateSink | undefined;
  let disconnect: (() => void) | undefined;
  let requested: (() => void) | undefined;
  let ended = false;
  let closed = false;

  function stopSource() {
    const stop = disconnect;
    disconnect = undefined;
    stop?.();
  }
  function cleanup() {
    if (closed) return;
    closed = ended = true;
    values.length = 0;
    stopSource();
    signal?.removeEventListener("abort", discard);
    abandoned?.unregister(events);
    const done = requested;
    requested = undefined;
    done?.();
  }
  function flush() {
    if (closed) return;
    const target = sink();
    if (!target) { cleanup(); return; }
    if (requested && values.length) {
      const done = requested;
      requested = undefined;
      target.enqueue(values.shift()!);
      done();
    }
    if (ended && !values.length) {
      target.close();
      cleanup();
    }
  }
  function discard() {
    values.length = 0;
    events.finish();
  }
  const events: HotspotStateEvents = {
    push(state) {
      if (!ended) {
        values.push(state);
        flush();
      }
    },
    finish() {
      ended = true;
      stopSource();
      flush();
    },
    discard,
    fail(error) {
      try { sink()?.error(error); } finally { cleanup(); }
    },
  };
  const output = readable<WifiHotspotState>(target => {
    if (typeof WeakRef === "function" && typeof globalThis.ReadableStream === "function") {
      const weak = new WeakRef(target);
      sink = () => weak.deref();
    } else {
      sink = () => target;
    }
    if (sessionClosed() || signal?.aborted) { discard(); return; }
    signal?.addEventListener("abort", discard, { once: true });
    try {
      disconnect = subscribe(events);
      if (ended) stopSource();
    } catch (error) { events.fail(error); }
  }, cleanup, 0, () => {
    if (sessionClosed() || signal?.aborted) { discard(); return; }
    return new Promise<void>(resolve => {
      requested = resolve;
      flush();
    });
  });
  if (!closed && typeof WeakRef === "function" && typeof globalThis.ReadableStream === "function") {
    abandoned?.register(output, cleanup, events);
  }
  return output;
}
