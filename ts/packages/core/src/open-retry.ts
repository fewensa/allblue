import { abortable } from "./abort.js";
import type { AccessOptions } from "./access.js";
import { abortError, CancelledError, InvalidArgumentError, throwIfAborted, TimeoutError } from "./errors.js";

export interface OpenRetry { maxAttempts: number; delayMs: number; timeoutMs: number }
export interface OpenOptions extends AccessOptions { retry?: OpenRetry }

const maxTimerMs = 0x7fffffff;

function hostClock(): (() => number) | undefined {
  const performance = (globalThis as { performance?: Performance }).performance;
  return performance?.now.bind(performance);
}

function wait(ms: number, signal: AbortSignal): Promise<void> {
  throwIfAborted(signal);
  return new Promise((resolve, reject) => {
    const abort = () => { clearTimeout(timer); reject(abortError(signal)); };
    const timer = setTimeout(() => { signal.removeEventListener("abort", abort); resolve(); }, ms);
    signal.addEventListener("abort", abort, { once: true });
  });
}

/** Prepare the authorized target once. An attempt must finish its cleanup before
 * rejecting with a classified transient error. A late channel is always closed. */
export async function openWithRetry<T, C extends { close(): Promise<void> }>(
  options: OpenOptions,
  prepare: (signal?: AbortSignal) => Promise<T>,
  attempt: (target: T, signal?: AbortSignal, remainingMs?: number) => Promise<C>,
  transient: (error: unknown) => boolean,
  now: (() => number) | undefined = hostClock(),
): Promise<C> {
  const { retry, signal } = options;
  throwIfAborted(signal);
  if (!retry) {
    return abortable(signal, async () => {
      const prepared = await prepare(signal);
      throwIfAborted(signal);
      return attempt(prepared, signal);
    }, undefined, ch => ch.close());
  }
  const { maxAttempts, delayMs, timeoutMs } = retry;
  if (!Number.isSafeInteger(maxAttempts) || maxAttempts < 1 ||
      !Number.isSafeInteger(delayMs) || delayMs < 0 ||
      !Number.isSafeInteger(timeoutMs) || timeoutMs < 1) {
    throw new InvalidArgumentError("Open retry requires positive attempts and timeout, and a nonnegative delay");
  }
  const deadline = now ? now() + timeoutMs : undefined;
  let timerBudget = timeoutMs;
  const controller = new AbortController();
  const timeout = () => controller.abort(new TimeoutError("Open deadline expired"));
  const cancel = () => controller.abort(signal?.reason ?? new CancelledError());
  let timer: ReturnType<typeof setTimeout>;
  function remaining() {
    const ms = now && deadline !== undefined ? Math.ceil(deadline - now()) : timerBudget;
    if (ms <= 0) timeout();
    throwIfAborted(controller.signal);
    return ms;
  }
  function arm() {
    const ms = now && deadline !== undefined ? deadline - now() : timerBudget;
    if (ms <= 0) timeout();
    else {
      const part = Math.min(maxTimerMs, Math.ceil(ms));
      timer = setTimeout(() => { timerBudget -= part; arm(); }, part);
    }
  }
  arm();
  signal?.addEventListener("abort", cancel, { once: true });
  try {
    const scope = controller.signal;
    const target = await abortable(scope, () => prepare(scope));
    for (let count = 1; ; count++) {
      const budget = remaining();
      try {
        const channel = await abortable(scope, () => attempt(target, scope, budget), undefined, ch => ch.close());
        // A synchronous host call can block the timer past its deadline.
        try { remaining(); } catch (error) { void channel.close().catch(() => {}); throw error; }
        return channel;
      } catch (error) {
        remaining();
        if (count === maxAttempts || !transient(error)) throw error;
      }
      const next = now ? now() + delayMs : undefined;
      let delay = delayMs;
      while (delay > 0) {
        const part = Math.min(maxTimerMs, remaining(), delay);
        await wait(part, scope);
        delay = next !== undefined && now ? Math.ceil(next - now()) : delay - part;
      }
    }
  } finally {
    clearTimeout(timer!);
    signal?.removeEventListener("abort", cancel);
  }
}
