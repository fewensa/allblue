import { throwIfAborted, abortError, abortable } from "@allbluex/core";
import {
  HidDisconnectedError,
  HidInvalidArgumentError,
  HidNotFoundError,
  HidPacketTooBigError,
  HidTimeoutError,
  normalizeDiscoverOptions,
  normalizeFeatureReportPayload,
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
import {
  copyView,
  deviceIdFor,
  getOptionalWebHid,
  getWebHid,
  lookupRegisteredWebHidDevice,
  mapWebHidError,
  toArrayBuffer,
  toHidInfo,
  type WebHidHostLike,
  type WebHidConnectionEvent,
  type WebHidDeviceLike,
  type WebHidInputReportEvent,
} from "./web_hid_types.js";

const DEFAULT_QUEUE_CAPACITY = 256;

interface WatcherEntry {
  enqueue(report: HidInputReport): void;
  close(): void;
}

export class ALLBlueHidDevice implements AsyncDisposable {
  private readonly trackBQueue: HidInputReport[] = [];
  private readonly readWaiters = new Set<() => void>();
  private readonly watchers = new Set<WatcherEntry>();
  private readonly onInputReport: (event: WebHidInputReportEvent) => void;
  private readonly onDisconnect: (event: WebHidConnectionEvent) => void;
  private closed = false;
  private closing: Promise<void> | undefined;

  private constructor(private readonly device: WebHidDeviceLike) {
    this.onInputReport = event => {
      if (this.closed) return;
      const report: HidInputReport = {
        reportId: event.reportId & 0xff,
        data: copyView(event.data),
      };
      if (this.trackBQueue.length >= DEFAULT_QUEUE_CAPACITY) {
        this.trackBQueue.shift();
      }
      this.trackBQueue.push(report);
      for (const watcher of this.watchers) {
        const clone = new Uint8Array(report.data.byteLength);
        clone.set(report.data);
        watcher.enqueue({ reportId: report.reportId, data: clone });
      }
      this.notifyReadWaiters();
    };

    this.onDisconnect = event => {
      if (event.device === this.device) {
        this.markDisconnected();
      }
    };

    this.device.addEventListener("inputreport", this.onInputReport);
    getOptionalWebHid()?.addEventListener?.("disconnect", this.onDisconnect);
  }

  static async devices(
    filterOrOptions?: HidDeviceFilter | HidDiscoverOptions,
  ): Promise<ALLBlueHidInfo[]> {
    const { filter, signal } = normalizeDiscoverOptions(filterOrOptions);
    throwIfAborted(signal);
    const hid = getWebHid();
    const raw = await abortable(signal, () => hid.getDevices());
    const list = raw.map(toHidInfo);
    return filter ? list.filter(filter) : list;
  }

  static discover(
    filterOrOptions?: HidDeviceFilter | HidDiscoverOptions,
  ): ReadableStream<ALLBlueHidInfo> {
    const { filter, signal } = normalizeDiscoverOptions(filterOrOptions);
    let stopped = false;
    let onConnect: ((event: WebHidConnectionEvent) => void) | undefined;
    let onAbort: (() => void) | undefined;

    const cleanup = () => {
      if (stopped) return;
      stopped = true;
      if (onConnect) {
        getOptionalWebHid()?.removeEventListener?.("connect", onConnect);
      }
      if (onAbort) {
        signal?.removeEventListener("abort", onAbort);
      }
    };

    return new ReadableStream<ALLBlueHidInfo>({
      start(controller) {
        if (signal?.aborted) {
          cleanup();
          controller.close();
          return;
        }
        let hid: WebHidHostLike;
        try {
          hid = getWebHid();
        } catch (error) {
          cleanup();
          controller.error(error);
          return;
        }
        const emit = (device: WebHidDeviceLike) => {
          if (stopped) return;
          const info = toHidInfo(device);
          if (filter && !filter(info)) return;
          try {
            controller.enqueue(info);
          } catch {
            cleanup();
          }
        };
        onAbort = () => {
          cleanup();
          try {
            controller.close();
          } catch {
            // Stream already closed.
          }
        };
        signal?.addEventListener("abort", onAbort, { once: true });

        onConnect = event => emit(event.device);
        hid.addEventListener?.("connect", onConnect);

        void hid.getDevices().then(
          devices => {
            for (const dev of devices) emit(dev);
          },
          error => {
            if (!stopped) {
              cleanup();
              try {
                controller.error(mapWebHidError(error, "WebHID discovery failed"));
              } catch {
                // Stream already closed.
              }
            }
          },
        );
      },
      cancel() {
        cleanup();
      },
    });
  }

  static async open(
    target: ALLBlueHidInfo | string,
    options?: HidOpenOptions,
  ): Promise<ALLBlueHidDevice> {
    throwIfAborted(options?.signal);
    const hid = getWebHid();
    const key = typeof target === "string" ? target : target.id || target.path;

    let device: WebHidDeviceLike | undefined = key
      ? lookupRegisteredWebHidDevice(key)
      : undefined;
    if (!device) {
      const granted = await abortable(options?.signal, () => hid.getDevices());
      if (typeof target === "string") {
        device = granted.find(d => deviceIdFor(d) === target);
      } else {
        device = granted.find(
          d =>
            deviceIdFor(d) === target.id ||
            (d.vendorId === target.vid &&
              d.productId === target.pid &&
              (target.usagePage === 0 ||
                (d.collections ?? []).some(
                  c =>
                    c.usagePage === target.usagePage &&
                    (target.usage === 0 || c.usage === target.usage),
                ))),
        );
      }
    }

    if (!device) {
      const filters =
        options?.filters ??
        (typeof target === "string"
          ? []
          : [
              {
                vendorId: target.vid,
                productId: target.pid,
                ...(target.usagePage ? { usagePage: target.usagePage } : {}),
                ...(target.usage ? { usage: target.usage } : {}),
              },
            ]);
      try {
        const picked = await abortable(options?.signal, () => hid.requestDevice({ filters }));
        device = picked[0];
      } catch (error) {
        throw mapWebHidError(error, "WebHID requestDevice failed");
      }
    }

    if (!device) {
      throw new HidNotFoundError("No matching WebHID device found");
    }
    try {
      if (!device.opened) {
        const selected = device;
        await abortable(options?.signal, () => selected.open(), undefined, () => selected.close());
      }
    } catch (error) {
      throw mapWebHidError(error, "Failed to open WebHID device");
    }
    return new ALLBlueHidDevice(device);
  }

  private notifyReadWaiters(): void {
    const waiters = Array.from(this.readWaiters);
    this.readWaiters.clear();
    for (const wake of waiters) wake();
  }

  private markDisconnected(): void {
    if (this.closed) return;
    this.closed = true;
    this.device.removeEventListener("inputreport", this.onInputReport);
    getOptionalWebHid()?.removeEventListener?.("disconnect", this.onDisconnect);
    for (const watcher of this.watchers) {
      watcher.close();
    }
    this.watchers.clear();
    this.notifyReadWaiters();
  }

  async writeOutputReport(
    reportId: number,
    payload: Uint8Array,
    options?: HidSignalOptions,
  ): Promise<number> {
    throwIfAborted(options?.signal);
    validateReportId(reportId);
    if (!(payload instanceof Uint8Array)) {
      throw new HidInvalidArgumentError("payload must be a Uint8Array");
    }
    if (this.closed) {
      throw new HidDisconnectedError("HID device closed");
    }
    try {
      await abortable(options?.signal, () => this.device.sendReport(reportId, toArrayBuffer(payload)));
      return payload.byteLength;
    } catch (error) {
      throw mapWebHidError(error, "WebHID sendReport failed");
    }
  }

  async readInputReport(maxBytes = 64, options?: HidReadOptions): Promise<HidInputReport> {
    if (!Number.isSafeInteger(maxBytes) || maxBytes < 0) {
      throw new HidInvalidArgumentError("maxBytes must be a non-negative integer");
    }
    const timeoutMs = options?.timeoutMs ?? 5000;
    const signal = options?.signal;
    const deadline = timeoutMs < 0 ? Number.POSITIVE_INFINITY : Date.now() + timeoutMs;

    for (;;) {
      throwIfAborted(signal);
      const next = this.trackBQueue[0];
      if (next) {
        if (next.data.byteLength > maxBytes) {
          throw new HidPacketTooBigError(
            `Input report (${next.data.byteLength} B) exceeds maxBytes (${maxBytes})`,
          );
        }
        this.trackBQueue.shift();
        return next;
      }
      if (this.closed) {
        throw new HidDisconnectedError("HID device closed");
      }
      if (timeoutMs === 0) {
        throw new HidTimeoutError("No HID input report immediately available");
      }
      const remaining = deadline - Date.now();
      if (remaining <= 0) {
        throw new HidTimeoutError(`readInputReport timed out after ${timeoutMs} ms`);
      }
      const outcome = await new Promise<"event" | "timeout">((resolve, reject) => {
        let timer: ReturnType<typeof setTimeout> | undefined;
        const cleanup = () => {
          this.readWaiters.delete(onEvent);
          if (timer !== undefined) clearTimeout(timer);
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
        this.readWaiters.add(onEvent);
        signal?.addEventListener("abort", onAbort, { once: true });
        if (Number.isFinite(remaining)) {
          timer = setTimeout(() => {
            cleanup();
            resolve("timeout");
          }, Math.max(0, remaining));
        }
      });
      if (outcome === "timeout" && this.trackBQueue.length === 0) {
        throw new HidTimeoutError(`readInputReport timed out after ${timeoutMs} ms`);
      }
    }
  }

  async clearReadBuffer(): Promise<void> {
    this.trackBQueue.length = 0;
  }

  async sendFeatureReport(
    reportId: number,
    payload: Uint8Array,
    options?: HidSignalOptions,
  ): Promise<void> {
    throwIfAborted(options?.signal);
    validateReportId(reportId);
    if (!(payload instanceof Uint8Array)) {
      throw new HidInvalidArgumentError("payload must be a Uint8Array");
    }
    if (this.closed) {
      throw new HidDisconnectedError("HID device closed");
    }
    try {
      await abortable(options?.signal, () => this.device.sendFeatureReport(reportId, toArrayBuffer(payload)));
    } catch (error) {
      throw mapWebHidError(error, "WebHID sendFeatureReport failed");
    }
  }

  async getFeatureReport(
    reportId: number,
    maxLength = 64,
    options?: HidSignalOptions,
  ): Promise<Uint8Array> {
    throwIfAborted(options?.signal);
    validateReportId(reportId);
    if (this.closed) {
      throw new HidDisconnectedError("HID device closed");
    }
    try {
      const view = await abortable(options?.signal, () => this.device.receiveFeatureReport(reportId));
      return normalizeFeatureReportPayload(reportId, copyView(view), maxLength);
    } catch (error) {
      throw mapWebHidError(error, "WebHID receiveFeatureReport failed");
    }
  }

  watchInputReports({ signal, queueCapacity }: HidWatchOptions = {}): ReadableStream<HidInputReport> {
    if (queueCapacity !== undefined && (!Number.isSafeInteger(queueCapacity) || queueCapacity < 1)) {
      throw new RangeError("queueCapacity must be positive");
    }
    if (this.closed) {
      throw new HidDisconnectedError("HID device closed");
    }
    const maxQueue = queueCapacity ?? DEFAULT_QUEUE_CAPACITY;
    let stopped = false;
    let entry: WatcherEntry | undefined;
    let onAbort: (() => void) | undefined;

    const cleanup = () => {
      if (stopped) return;
      stopped = true;
      if (entry) this.watchers.delete(entry);
      if (onAbort) signal?.removeEventListener("abort", onAbort);
    };

    return new ReadableStream<HidInputReport>(
      {
        start: controller => {
          if (signal?.aborted) {
            cleanup();
            controller.close();
            return;
          }
          onAbort = () => {
            cleanup();
            try {
              controller.close();
            } catch {
              // Stream already closed.
            }
          };
          signal?.addEventListener("abort", onAbort, { once: true });
          entry = {
            enqueue(report) {
              if (stopped) return;
              if ((controller.desiredSize ?? 1) <= 0) return;
              try {
                controller.enqueue(report);
              } catch {
                cleanup();
              }
            },
            close() {
              if (stopped) return;
              cleanup();
              try {
                controller.close();
              } catch {
                // Stream already closed.
              }
            },
          };
          this.watchers.add(entry);
        },
        cancel() {
          cleanup();
        },
      },
      { highWaterMark: maxQueue },
    );
  }

  close(): Promise<void> {
    return (this.closing ??= (async () => {
      this.markDisconnected();
      await this.device.close().catch(() => {});
    })());
  }

  [Symbol.asyncDispose](): Promise<void> {
    return this.close();
  }
}
