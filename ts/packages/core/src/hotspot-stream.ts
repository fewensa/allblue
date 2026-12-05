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

function invalidatePullOnRelease<T>(stream: ReadableStream<T>, invalidate: () => void) {
  const getReader = stream.getReader.bind(stream);
  stream.getReader = ((options?: ReadableStreamGetReaderOptions) => {
    const reader = getReader(options);
    const release = reader.releaseLock.bind(reader);
    let released = false;
    reader.releaseLock = () => {
      if (released) return;
      release();
      released = true;
      invalidate();
    };
    return reader;
  }) as typeof stream.getReader;
}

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
  function invalidateDemand() {
    const done = requested;
    requested = undefined;
    done?.();
  }
  function cleanup() {
    if (closed) return;
    closed = ended = true;
    values.length = 0;
    stopSource();
    signal?.removeEventListener("abort", discard);
    abandoned?.unregister(events);
    invalidateDemand();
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
  // A released reader rejects its pending reads without cancelling the stream.
  // Never send a state to its stale underlying pull.
  invalidatePullOnRelease(output, invalidateDemand);
  if (!closed && typeof WeakRef === "function" && typeof globalThis.ReadableStream === "function") {
    abandoned?.register(output, cleanup, events);
  }
  return output;
}
