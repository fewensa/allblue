import { abortError } from "@allbluex/core";

export function wakeWaiters(waiters: Set<() => void>): void {
  const pending = Array.from(waiters);
  waiters.clear();
  for (const wake of pending) wake();
}

export function waitForEvent(
  bucket: Set<() => void>,
  signal?: AbortSignal,
  timeoutMs?: number,
): Promise<"event" | "timeout"> {
  if (signal?.aborted) {
    return Promise.reject(abortError(signal));
  }
  return new Promise<"event" | "timeout">((resolve, reject) => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const cleanup = () => {
      bucket.delete(onEvent);
      if (timer !== undefined) {
        clearTimeout(timer);
      }
      signal?.removeEventListener("abort", onAbort);
    };
    const onEvent = () => {
      cleanup();
      resolve("event");
    };
    const onAbort = () => {
      cleanup();
      reject(abortError(signal));
    };
    bucket.add(onEvent);
    signal?.addEventListener("abort", onAbort, { once: true });
    if (timeoutMs !== undefined) {
      timer = setTimeout(() => {
        cleanup();
        resolve("timeout");
      }, Math.max(0, timeoutMs));
    }
  });
}
