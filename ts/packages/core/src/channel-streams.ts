interface Push<T> {
  readonly desiredSize: number | null;
  enqueue(value: T): void;
  close(): void;
  error(reason: unknown): void;
}
type Start<T> = (sink: Push<T>) => void;

// Older JSCore hosts use the reader/writer subset needed for byte streams.
export function readable<T>(start: Start<T>, cancel: () => void | Promise<void>, capacity = 1,
  pull?: (sink: Push<T>) => void | Promise<void>): ReadableStream<T> {
  if (typeof globalThis.ReadableStream === "function") {
    return new ReadableStream<T>(pull ? { start, cancel, pull } : { start, cancel }, { highWaterMark: capacity });
  }
  const queue: T[] = [];
  type Result = ReadableStreamReadResult<T>;
  const pending: { resolve: (value: Result) => void; reject: (error: unknown) => void }[] = [];
  let ended = false;
  let failed = false;
  let failure: unknown;
  let locked = false;
  let pulling = false;
  function requestPull() {
    if (!pull || pulling || ended || !pending.length) return;
    pulling = true;
    Promise.resolve().then(() => {
      if (!ended && pending.length) return pull(sink);
    }).then(() => {
      pulling = false;
      requestPull();
    }, error => sink.error(error));
  }
  const done: Result = { done: true, value: undefined };
  const sink: Push<T> = {
    get desiredSize() { return capacity - queue.length; },
    enqueue(value) {
      if (ended) return;
      const waiter = pending.shift();
      if (waiter) waiter.resolve({ done: false, value });
      else queue.push(value);
    },
    close() {
      ended = true;
      for (const waiter of pending.splice(0)) waiter.resolve(done);
    },
    error(reason) {
      ended = failed = true;
      failure = reason;
      queue.length = 0;
      for (const waiter of pending.splice(0)) waiter.reject(reason);
    },
  };
  async function stop() {
    queue.length = 0;
    if (ended) return;
    sink.close();
    await cancel();
  }
  const stream = {
    get locked() { return locked; },
    cancel: stop,
    getReader() {
      if (locked) throw new TypeError("Stream is locked");
      locked = true;
      let released = false;
      return {
        async read(): Promise<Result> {
          if (released) throw new TypeError("Reader released");
          if (failed) throw failure;
          if (queue.length) return { done: false, value: queue.shift()! };
          if (ended) return done;
          return new Promise((resolve, reject) => {
            pending.push({ resolve, reject });
            requestPull();
          });
        },
        cancel: stop,
        releaseLock() {
          if (released) return;
          for (const waiter of pending.splice(0)) waiter.reject(new TypeError("Reader released"));
          released = true;
          locked = false;
        },
      };
    },
    async *[Symbol.asyncIterator]() {
      const reader = this.getReader();
      try {
        for (;;) {
          const item = await reader.read();
          if (item.done) return;
          yield item.value;
        }
      } finally { await reader.cancel(); reader.releaseLock(); }
    },
  };
  try { start(sink); } catch (error) { sink.error(error); }
  return stream as unknown as ReadableStream<T>;
}

export function writable(write: (bytes: Uint8Array) => Promise<void>, close: () => Promise<void>) {
  if (typeof globalThis.WritableStream === "function") {
    return new WritableStream<Uint8Array>({ write, close, abort: close });
  }
  let locked = false;
  return {
    get locked() { return locked; },
    close, abort: close,
    getWriter() {
      if (locked) throw new TypeError("Stream is locked");
      locked = true;
      let released = false;
      return {
        ready: Promise.resolve(),
        write(bytes: Uint8Array) { return released ? Promise.reject(new TypeError("Writer released")) : write(bytes); },
        close, abort: close,
        releaseLock() { if (!released) locked = false; released = true; },
      };
    },
  } as unknown as WritableStream<Uint8Array>;
}

export class Broadcast<T> {
  private sinks = new Map<Push<T>, () => void>();
  private ended = false;
  constructor(private copy = (value: T) => value instanceof Uint8Array ? new Uint8Array(value) as T : value) {}
  watch(signal?: AbortSignal, capacity = 64, initial?: T) {
    let detach: () => void = () => {};
    return readable<T>(sink => {
      detach = () => {
        signal?.removeEventListener("abort", stop);
        this.sinks.delete(sink);
      };
      const stop = () => { detach(); sink.close(); };
      if (initial !== undefined && !signal?.aborted) sink.enqueue(initial);
      if (this.ended || signal?.aborted) return stop();
      this.sinks.set(sink, stop);
      signal?.addEventListener("abort", stop);
    }, () => detach(), capacity);
  }
  send(value: T) {
    for (const sink of this.sinks.keys()) {
      if ((sink.desiredSize ?? 0) > 0) sink.enqueue(this.copy(value));
    }
  }
  close() {
    this.ended = true;
    for (const stop of this.sinks.values()) stop();
  }
}
