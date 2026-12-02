import type { Packet, WatchOptions } from "@allbluex/core";

interface Subscription {
  push(bytes: Uint8Array, source?: Omit<Packet, "data">): void;
  close(): void;
}

export class PacketStreams {
  private readonly subscriptions = new Set<Subscription>();

  push(bytes: Uint8Array, source?: Omit<Packet, "data">): void {
    for (const sub of this.subscriptions) sub.push(bytes, source);
  }

  close(): void {
    for (const sub of this.subscriptions) sub.close();
  }

  watch({ signal, queueCapacity = 256 }: WatchOptions): ReadableStream<Packet> {
    if (!Number.isSafeInteger(queueCapacity) || queueCapacity < 1) throw new RangeError("queueCapacity must be positive");
    let cleanup = () => {};
    return new ReadableStream<Packet>({
      start: controller => {
        if (signal?.aborted) { controller.error(signal.reason); return; }
        const abort = () => { cleanup(); controller.error(signal?.reason); };
        const sub: Subscription = {
          push(bytes, source) {
            if ((controller.desiredSize ?? 0) > 0) controller.enqueue({ data: bytes.slice(), ...source });
          },
          close() { cleanup(); controller.close(); },
        };
        cleanup = () => {
          signal?.removeEventListener("abort", abort);
          this.subscriptions.delete(sub);
        };
        this.subscriptions.add(sub);
        signal?.addEventListener("abort", abort, { once: true });
      },
      cancel: () => cleanup(),
    }, { highWaterMark: queueCapacity });
  }
}
