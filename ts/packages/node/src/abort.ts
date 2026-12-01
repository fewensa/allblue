// The C ABI can interrupt outstanding channel I/O by closing its channel.
export async function abortable<T>(signal: AbortSignal | undefined, operation: () => Promise<T>,
  cancel?: () => void, discard?: (result: T) => Promise<void>): Promise<T> {
  signal?.throwIfAborted();
  if (!signal) return operation();
  let onAbort: () => void;
  const abort = new Promise<never>((_, reject) => {
    onAbort = () => { reject(signal.reason); cancel?.(); };
    signal.addEventListener("abort", onAbort, { once: true });
  });
  try {
    return await Promise.race([abort, operation().then(async value => {
      if (signal.aborted) { await discard?.(value); throw signal.reason; }
      return value;
    })]);
  } finally { signal.removeEventListener("abort", onAbort!); }
}
