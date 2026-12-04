import { throwIfAborted, abortable, openWithRetry, TimeoutError } from "@allbluex/core";
import {
  HidOp,
  HidWatchKind,
  convertRawHidInfo,
  hidAddon,
  nativeHidCall,
  translateHidError,
  type HidHandle,
  type RawHidInfo,
} from "./binding.js";
import {
  HidDisconnectedError,
  HidInvalidArgumentError,
  HidTimeoutError,
  HidUnsupportedError,
  normalizeDiscoverOptions,
  validateReportId,
  type ALLBlueHidInfo,
  type HidDeviceFilter,
  type HidDiscoverOptions,
  type HidInputReport,
  type HidOpenOptions,
  type HidReadOptions,
  type HidSignalOptions,
  type HidWatchOptions,
  type HidWriteReport,
  type HidWriteReportOptions,
} from "./hid_types.js";
import { resolveHidLibrary } from "./resolver.js";

let readyPromise: Promise<void> | undefined;

function ensureLoaded(): Promise<void> {
  return (readyPromise ??= resolveHidLibrary()
    .then(libPath => {
      hidAddon().load(libPath);
    })
    .catch(error => {
      readyPromise = undefined;
      throw error;
    }));
}

function createNativeStream<T>(
  signal: AbortSignal | undefined,
  register: (sink: {
    push(value: T): void;
    finish(): void;
    fail(reason: unknown): void;
  }) => (() => void) | Promise<() => void>,
  capacity?: number,
): ReadableStream<T> {
  let controller: ReadableStreamDefaultController<T> | undefined;
  let stopped = false;
  let stopFn: (() => void) | undefined;
  let ready: Promise<void> | undefined;

  const cleanup = () => {
    if (stopped) return;
    stopped = true;
    signal?.removeEventListener("abort", onAbort);
    stopFn?.();
    stopFn = undefined;
  };
  const onAbort = () => sink.finish();

  const sink = {
    push(value: T) {
      if (!stopped && controller) {
        if (capacity === undefined || (controller.desiredSize ?? 0) > 0) {
          try {
            controller.enqueue(value);
          } catch {
            cleanup();
          }
        }
      }
    },
    finish() {
      if (!stopped) {
        try {
          controller?.close();
        } catch {
          // Already closed.
        }
        cleanup();
      }
    },
    fail(reason: unknown) {
      if (!stopped) {
        try {
          controller?.error(translateHidError(reason));
        } catch {
          // Already closed or errored.
        }
        cleanup();
      }
    },
  };

  return new ReadableStream<T>(
    {
      start(c) {
        controller = c;
        if (signal?.aborted) {
          sink.finish();
          return;
        }
        signal?.addEventListener("abort", onAbort, { once: true });
        try {
          const registered = register(sink);
          if (typeof registered === "function") {
            stopFn = registered;
          } else {
            ready = registered.then(
              fn => {
                if (stopped) fn();
                else stopFn = fn;
              },
              err => sink.fail(err),
            );
          }
        } catch (error) {
          sink.fail(error);
        }
      },
      cancel() {
        cleanup();
        return ready;
      },
    },
    { highWaterMark: capacity ?? 1 },
  );
}

export class ALLBlueHidDevice implements AsyncDisposable {
  private closing: Promise<void> | undefined;
  private readonly subscriptions = new Set<() => Promise<void>>();

  private constructor(private readonly handle: HidHandle) {}

  static async devices(
    filterOrOptions?: HidDeviceFilter | HidDiscoverOptions,
  ): Promise<ALLBlueHidInfo[]> {
    const { filter, signal } = normalizeDiscoverOptions(filterOrOptions);
    throwIfAborted(signal);
    await ensureLoaded();
    const raw = await abortable(signal, () =>
      nativeHidCall(() => hidAddon().run(HidOp.Devices, null, null, 0)),
    );
    const list = raw.map(convertRawHidInfo);
    return filter ? list.filter(filter) : list;
  }

  static async isDiscovering(): Promise<boolean> {
    await ensureLoaded();
    return nativeHidCall(async () => hidAddon().discoveryCurrent());
  }

  static watchDiscoveryState({ signal }: HidSignalOptions = {}): ReadableStream<boolean> {
    return createNativeStream(signal, async sink => {
      await ensureLoaded();
      const api = hidAddon();
      const watch = api.discoveryStart();
      let timer: ReturnType<typeof setTimeout>;
      let closed = false;
      const poll = () => {
        if (closed) return;
        try {
          let current: boolean | undefined;
          while (!closed && (current = api.discoveryNext(watch)) !== undefined) sink.push(current);
          if (!closed) timer = setTimeout(poll, 25);
        } catch (error) { sink.fail(error); }
      };
      poll();
      return () => {
        closed = true;
        clearTimeout(timer);
        api.discoveryClose(watch);
      };
    });
  }

  static discover(
    filterOrOptions?: HidDeviceFilter | HidDiscoverOptions,
  ): ReadableStream<ALLBlueHidInfo> {
    const { filter, signal, queueCapacity } = normalizeDiscoverOptions(filterOrOptions);
    return createNativeStream<ALLBlueHidInfo>(
      signal,
      async sink => {
        await ensureLoaded();
        const token = hidAddon().observe<RawHidInfo>(
          HidWatchKind.Discover,
          null,
          queueCapacity ?? 0,
          raw => {
            const info = convertRawHidInfo(raw);
            if (!filter || filter(info)) {
              sink.push(info);
            }
          },
        );
        let timer: ReturnType<typeof setTimeout>;
        const poll = () => {
          try {
            if (hidAddon().discoveryStatus(token)) timer = setTimeout(poll, 25);
          } catch (error) { sink.fail(error); }
        };
        poll();
        return () => {
          clearTimeout(timer);
          void hidAddon().stop(token);
        };
      },
      queueCapacity,
    );
  }

  static async open(
    target: ALLBlueHidInfo | string,
    options: HidOpenOptions = {},
  ): Promise<ALLBlueHidDevice> {
    const { retry, signal } = options;
    throwIfAborted(signal);
    const deviceIdOrPath = typeof target === "string" ? target : target.path || target.id;
    if (!deviceIdOrPath || deviceIdOrPath.includes("\0")) {
      throw new HidInvalidArgumentError("HID target must specify a non-empty id or path");
    }

    if (retry && ([[retry.maxAttempts, 1], [retry.delayMs, 0], [retry.timeoutMs, 1]] as const)
      .some(([value, minimum]) => !Number.isInteger(value) || value < minimum || value > 0xffffffff)) {
      throw new HidInvalidArgumentError("HID open retry exceeds the native unsigned 32-bit options");
    }
    const bounded = retry ? { ...options, retry: { ...retry, maxAttempts: 1 } } : options;
    const prepare = async () => { await ensureLoaded(); return deviceIdOrPath; };
    const attempt = async (path: string, scopedSignal?: AbortSignal, remainingMs?: number) => {
      const api = hidAddon();
      let control: HidHandle | undefined;
      try {
        if (retry || scopedSignal) {
          control = await nativeHidCall(async () => api.openToken(
            retry?.maxAttempts ?? 0, retry?.delayMs ?? 0, remainingMs ?? 0,
          ));
          if (!control && retry) throw new HidUnsupportedError("Native HID open control is unavailable");
        }
        const cancel = () => { if (control) api.cancelOpen(control); };
        scopedSignal?.addEventListener("abort", cancel, { once: true });
        try {
          throwIfAborted(scopedSignal);
          const handle = await nativeHidCall(() => api.run(HidOp.Open, null, path, control ?? 0));
          return new ALLBlueHidDevice(handle);
        } finally { scopedSignal?.removeEventListener("abort", cancel); }
      } catch (error) {
        throwIfAborted(scopedSignal);
        throw error;
      }
    };
    try {
      return await openWithRetry(bounded, prepare, attempt, () => false);
    } catch (error) {
      if (error instanceof TimeoutError) throw new HidTimeoutError(error.message);
      throw error;
    }
  }

  static async openCustomLoopback(options?: HidSignalOptions): Promise<ALLBlueHidDevice> {
    throwIfAborted(options?.signal);
    await ensureLoaded();
    const handle = await abortable(options?.signal, () =>
      nativeHidCall(() => hidAddon().run(HidOp.Loopback, null, null, 0)),
      undefined, handle => new ALLBlueHidDevice(handle).close(),
    );
    return new ALLBlueHidDevice(handle);
  }

  async writeOutputReport(
    reportId: number,
    payload: Uint8Array,
    options?: HidSignalOptions,
  ): Promise<number> {
    validateReportId(reportId);
    if (!(payload instanceof Uint8Array)) {
      throw new HidInvalidArgumentError("payload must be a Uint8Array");
    }
    return abortable(
      options?.signal,
      () => nativeHidCall(() => hidAddon().run(HidOp.WriteOutput, this.handle, reportId, payload)),
      () => {
        void this.close().catch(() => {});
      },
    );
  }

  async writeReport(reportId: number, data: Uint8Array, { onSubmitted }: HidWriteReportOptions = {}): Promise<HidWriteReport> {
    validateReportId(reportId);
    if (!(data instanceof Uint8Array)) throw new HidInvalidArgumentError("payload must be a Uint8Array");
    let callbackFailure: { error: unknown } | undefined;
    const raw = await nativeHidCall(() => hidAddon().run(HidOp.WriteReport, this.handle, reportId, {
      data, onSubmitted: onSubmitted && (() => {
        try { onSubmitted(); } catch (error) { callbackFailure = { error }; }
      }),
    }));
    if (callbackFailure) throw callbackFailure.error;
    const { error, ...progress } = raw;
    return {
      ...progress,
      outcome: (["success", "failure", "cancelled"] as const)[raw.outcome] ?? "failure",
      confirmation: raw.confirmation === 1 ? "osAccepted" : "driverAccepted",
      ...(error ? { error: translateHidError(error) as Error } : {}),
    };
  }

  cancelWrites(): void {
    try { hidAddon().cancelWrites(this.handle); } catch (error) { throw translateHidError(error); }
  }

  async readInputReport(maxBytes = 64, options?: HidReadOptions): Promise<HidInputReport> {
    if (!Number.isSafeInteger(maxBytes) || maxBytes < 0) {
      throw new HidInvalidArgumentError("maxBytes must be a non-negative integer");
    }
    const timeoutMs = options?.timeoutMs ?? 5000;
    return abortable(
      options?.signal,
      () => nativeHidCall(() => hidAddon().run(HidOp.ReadInput, this.handle, maxBytes, timeoutMs)),
      () => {
        void this.close().catch(() => {});
      },
    );
  }

  clearReadBuffer(): Promise<void> {
    return nativeHidCall(() => hidAddon().run(HidOp.Clear, this.handle, null, 0));
  }

  async sendFeatureReport(
    reportId: number,
    payload: Uint8Array,
    options?: HidSignalOptions,
  ): Promise<void> {
    validateReportId(reportId);
    if (!(payload instanceof Uint8Array)) {
      throw new HidInvalidArgumentError("payload must be a Uint8Array");
    }
    return abortable(options?.signal, () =>
      nativeHidCall(() => hidAddon().run(HidOp.SendFeature, this.handle, reportId, payload)),
    );
  }

  async getFeatureReport(
    reportId: number,
    maxLength = 64,
    options?: HidSignalOptions,
  ): Promise<Uint8Array> {
    validateReportId(reportId);
    if (!Number.isSafeInteger(maxLength) || maxLength < 0) {
      throw new HidInvalidArgumentError("maxLength must be a non-negative integer");
    }
    return abortable(options?.signal, () =>
      nativeHidCall(() => hidAddon().run(HidOp.GetFeature, this.handle, reportId, maxLength)),
    );
  }

  watchInputReports({ signal, queueCapacity }: HidWatchOptions = {}): ReadableStream<HidInputReport> {
    if (queueCapacity !== undefined && (!Number.isSafeInteger(queueCapacity) || queueCapacity < 1)) {
      throw new RangeError("queueCapacity must be positive");
    }
    return createNativeStream<HidInputReport>(
      signal,
      sink => {
        if (this.closing) {
          throw new HidDisconnectedError("HID device closed");
        }
        const token = hidAddon().observe<HidInputReport>(
          HidWatchKind.Report,
          this.handle,
          queueCapacity ?? 0,
          report => sink.push(report),
        );
        const finish = async () => {
          await hidAddon().stop(token);
          sink.finish();
        };
        this.subscriptions.add(finish);
        return () => {
          this.subscriptions.delete(finish);
          void hidAddon().stop(token);
        };
      },
      queueCapacity,
    );
  }

  close(): Promise<void> {
    return (this.closing ??= nativeHidCall(() =>
      hidAddon().run(HidOp.Close, this.handle, null, 0),
    ).finally(async () => {
      await Promise.all(Array.from(this.subscriptions, finish => finish()));
    }));
  }

  [Symbol.asyncDispose](): Promise<void> {
    return this.close();
  }
}

export async function openCustomHidLoopback(options?: HidSignalOptions): Promise<ALLBlueHidDevice> {
  return ALLBlueHidDevice.openCustomLoopback(options);
}
