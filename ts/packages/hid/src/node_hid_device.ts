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

async function abortable<T>(
  signal: AbortSignal | undefined,
  operation: () => Promise<T>,
  cancel?: () => void,
): Promise<T> {
  signal?.throwIfAborted();
  if (!signal) return operation();
  let onAbort: () => void;
  const aborted = new Promise<never>((_, reject) => {
    onAbort = () => {
      reject(signal.reason ?? new Error("Operation aborted"));
      cancel?.();
    };
    signal.addEventListener("abort", onAbort, { once: true });
  });
  try {
    return await Promise.race([aborted, operation()]);
  } finally {
    signal.removeEventListener("abort", onAbort!);
  }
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
  const onAbort = () => sink.fail(signal?.reason ?? new Error("Stream aborted"));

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
          sink.fail(signal.reason ?? new Error("Stream aborted"));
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
    signal?.throwIfAborted();
    await ensureLoaded();
    const raw = await abortable(signal, () =>
      nativeHidCall(() => hidAddon().run(HidOp.Devices, null, null, 0)),
    );
    const list = raw.map(convertRawHidInfo);
    return filter ? list.filter(filter) : list;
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
        return () => {
          void hidAddon().stop(token);
        };
      },
      queueCapacity,
    );
  }

  static async open(
    target: ALLBlueHidInfo | string,
    options?: HidOpenOptions,
  ): Promise<ALLBlueHidDevice> {
    options?.signal?.throwIfAborted();
    const deviceIdOrPath = typeof target === "string" ? target : target.path || target.id;
    if (!deviceIdOrPath) {
      throw new HidInvalidArgumentError("HID target must specify a non-empty id or path");
    }
    await ensureLoaded();
    const handle = await abortable(options?.signal, () =>
      nativeHidCall(() => hidAddon().run(HidOp.Open, null, deviceIdOrPath, 0)),
    );
    return new ALLBlueHidDevice(handle);
  }

  static async openCustomLoopback(options?: HidSignalOptions): Promise<ALLBlueHidDevice> {
    options?.signal?.throwIfAborted();
    await ensureLoaded();
    const handle = await abortable(options?.signal, () =>
      nativeHidCall(() => hidAddon().run(HidOp.Loopback, null, null, 0)),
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
