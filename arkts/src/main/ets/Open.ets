import { abortable, throwIfAborted } from './Cancellation';
import { HidInvalidArgumentError, InvalidArgumentError } from './Errors';
import { NativeLease, NativeOpenOptions, nativeCall } from './Native';
import { OpenOptions } from './Options';

export function controlledOpen<T extends NativeLease>(options: OpenOptions | undefined,
  start: (options: NativeOpenOptions) => Promise<T>, hid: boolean = false): Promise<T> {
  const signal = options?.signal;
  return abortable(signal, () => nativeCall(() => {
    throwIfAborted(signal);
    const retry = options?.retry;
    if (retry !== undefined &&
        (!valid(retry.maxAttempts, 1) || !valid(retry.delayMs, 0) || !valid(retry.timeoutMs, 1))) {
      const message = 'Open retry requires positive attempts and timeout, and a nonnegative delay within u32';
      throw hid ? new HidInvalidArgumentError(message) : new InvalidArgumentError(message);
    }
    const job: NativeOpenOptions = { interactive: options?.interactive ?? false, retry: retry, signal: signal };
    return start(job);
  }, hid), undefined, (lease: T): Promise<void> => nativeCall(() => lease.close(), hid));
}

function valid(value: number, min: number): boolean {
  return Number.isInteger(value) && value >= min && value <= 0xffffffff;
}
