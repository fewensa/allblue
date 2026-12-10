import type { NativeError, NativeEvent, NativeHandle, NativeModule } from 'liballblue_ohos_napi.so';
import { AbortSignal, throwIfAborted } from './Cancellation';
import { NativeStatusError } from './Native';
import { napiSubscription } from './NapiSubscription';
import { OpenRetry } from './Options';
import { EventSink, Stop } from './Stream';

export function napiError(error: Error): Error {
  const status = (error as NativeError).status;
  return typeof status === 'number' ? new NativeStatusError(status, error.message) : error;
}

export async function napiCall<T>(call: () => Promise<T>): Promise<T> {
  try {
    return await call();
  } catch (error) {
    throw napiError(error as Error);
  }
}

export function napiSync<T>(call: () => T): T {
  try {
    return call();
  } catch (error) {
    throw napiError(error as Error);
  }
}

export function napiWatch<T, R>(native: NativeModule, sink: EventSink<T>,
  subscribe: (callback: (event: NativeEvent<R>) => void) => Promise<NativeHandle>,
  convert: (raw: R) => T | undefined): Stop {
  return napiSubscription<T>(sink, () => subscribe((event: NativeEvent<R>): void => {
    if (sink.done) return;
    if (event.kind === 'end') {
      sink.finish();
    } else if (event.kind === 'error') {
      sink.fail(napiError(event.error));
    } else {
      try {
        const value = convert(event.value);
        if (value !== undefined) sink.push(value);
      } catch (error) {
        sink.fail(error as Error);
      }
    }
  }), (token: NativeHandle): Promise<void> => napiCall(() => native.unsubscribe(token)), napiError);
}

/** Attach the signal before giving the control handle to a native worker. */
export async function withOpenControl<T>(native: NativeModule, retry: OpenRetry | undefined,
  signal: AbortSignal | undefined, invoke: (handle?: NativeHandle) => Promise<T>, hid: boolean = false): Promise<T> {
  throwIfAborted(signal);
  if (retry === undefined && signal === undefined) return napiCall(() => invoke());
  const handle = await napiCall(() => native.invoke(hid ? 'hidCreateOpenControl' : 'createOpenControl', {
    maxAttempts: retry?.maxAttempts, delayMs: retry?.delayMs, timeoutMs: retry?.timeoutMs,
  }));
  const cancel = (): void => native.cancelOpen(handle);
  signal?.addEventListener('abort', cancel);
  try {
    throwIfAborted(signal);
    return await napiCall(() => invoke(handle));
  } finally {
    signal?.removeEventListener('abort', cancel);
    // The operation may already have produced a resource which its caller owns.
    // A control disposal failure must not discard that resource.
    await napiCall(() => native.invoke(hid ? 'hidCloseOpenControl' : 'closeOpenControl', { handle: handle })).catch((): void => {});
  }
}
