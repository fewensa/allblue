import { throwIfAborted, abortError } from "./errors.js";
// A late successful open must release its handle if cancellation already won.
export async function abortable<T>(signal: AbortSignal | undefined, operation: () => Promise<T>,
  cancel?: () => void, discard?: (result: T) => Promise<void>): Promise<T> {
  throwIfAborted(signal);
  if (!signal) return operation();
  let onAbort: () => void;
  const abort = new Promise<never>((_, reject) => {
    onAbort = () => { reject(abortError(signal)); cancel?.(); };
    signal.addEventListener("abort", onAbort, { once: true });
  });
  try {
    return await Promise.race([abort, operation().then(async value => {
      if (signal.aborted) { await discard?.(value); throw abortError(signal); }
      return value;
    })]);
  } finally { signal.removeEventListener("abort", onAbort!); }
}
