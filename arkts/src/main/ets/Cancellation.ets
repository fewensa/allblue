import { CancelledError } from './Errors';

export interface AbortListenerOptions { once?: boolean }

/** Cancellation token for HarmonyOS, which has no browser AbortSignal. */
export class AbortSignal {
  private canceled: boolean = false;
  private abortReason?: Error;
  private readonly listeners: Set<() => void> = new Set<() => void>();

  get aborted(): boolean { return this.canceled; }
  get reason(): Error | undefined { return this.abortReason; }

  addEventListener(_type: string, listener: () => void, _options?: AbortListenerOptions): void {
    if (!this.canceled) this.listeners.add(listener);
  }
  removeEventListener(_type: string, listener: () => void): void {
    this.listeners.delete(listener);
  }
  abort(reason: Error = new CancelledError()): void {
    if (this.canceled) return;
    this.canceled = true;
    this.abortReason = reason;
    const listeners = Array.from(this.listeners);
    this.listeners.clear();
    listeners.forEach((listener: () => void) => listener());
  }
}

export class AbortController {
  readonly signal: AbortSignal = new AbortSignal();
  abort(reason?: Error): void { this.signal.abort(reason); }
}

export function abortError(signal?: AbortSignal): Error {
  const reason = signal?.reason;
  if (reason?.name === 'TimeoutError') return reason;
  const error = new CancelledError(reason?.message);
  error.name = 'AbortError';
  return error;
}

export function throwIfAborted(signal?: AbortSignal): void {
  if (signal?.aborted) throw abortError(signal);
}

/** Cancel a caller's wait and dispose a resource if the native operation succeeds late. */
export function abortable<T>(signal: AbortSignal | undefined, operation: () => Promise<T>,
  cancel?: () => void, discard?: (result: T) => Promise<void>): Promise<T> {
  if (signal === undefined) return operation();
  if (signal.aborted) return Promise.reject(abortError(signal));
  return new Promise<T>((resolve, reject) => {
    const onAbort = (): void => {
      reject(abortError(signal));
      cancel?.();
    };
    signal.addEventListener('abort', onAbort);
    // A native call can throw synchronously while decoding its arguments.
    Promise.resolve().then((): Promise<T> => {
      throwIfAborted(signal);
      return operation();
    }).then((result: T): void => {
      signal.removeEventListener('abort', onAbort);
      if (signal.aborted) {
        discard?.(result).catch((): void => {});
      } else {
        resolve(result);
      }
    }, (error: Error): void => {
      signal.removeEventListener('abort', onAbort);
      reject(error);
    });
  });
}
