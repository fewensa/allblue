import { translate } from "./binding.js";

// Native callbacks must not keep an abandoned stream alive.
const finalizers = new FinalizationRegistry<() => void>(stop => stop());
export interface Subscription<T> {
  push(value: T): void;
  finish(): void;
  fail(reason: unknown): void;
  readonly done: boolean;
  readonly signal: AbortSignal;
}
type Register<T> = (sink: Subscription<T>) => (() => void) | Promise<() => void>;

export function stream<T>(signal: AbortSignal | undefined, register: Register<T>, capacity?: number) {
  let controller: WeakRef<ReadableStreamDefaultController<T>>;
  let stopped = false;
  let registration: AbortController | undefined;
  let stop: (() => void) | undefined;
  let ready: Promise<void> | undefined;
  const abort = () => sink.finish();
  function cleanup() {
    stopped = true;
    registration?.abort();
    signal?.removeEventListener("abort", abort);
    finalizers.unregister(sink);
    stop?.();
    stop = undefined;
  }
  const sink: Subscription<T> = {
    get done() { return stopped; },
    get signal() { return (registration ??= new AbortController()).signal; },
    push(value) {
      const c = controller.deref();
      if (!c) cleanup();
      else if (!stopped && (capacity === undefined || (c.desiredSize ?? 0) > 0)) c.enqueue(value);
    },
    finish() { if (!stopped) { controller.deref()?.close(); cleanup(); } },
    fail(reason) { if (!stopped) { controller.deref()?.error(translate(reason)); cleanup(); } },
  };
  const output = new ReadableStream<T>({
    start(c) {
      controller = new WeakRef(c);
      if (signal?.aborted) { sink.finish(); return; }
      signal?.addEventListener("abort", abort, { once: true });
      try {
        const registered = register(sink);
        if (typeof registered === "function") stop = registered;
        else ready = registered.then(fn => { if (stopped) fn(); else stop = fn; }, e => sink.fail(e));
      } catch (error) { sink.fail(error); }
    },
    cancel() { cleanup(); return ready; },
  }, { highWaterMark: capacity ?? 1 });
  if (!stopped) finalizers.register(output, cleanup, sink);
  return output;
}
