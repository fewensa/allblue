import { AbortSignal } from './Cancellation';
import { DisconnectedError, HidDisconnectedError } from './Errors';
import { nativeStream } from './Native';
import { EventSink, EventStream, Start, Stop } from './Stream';

export class OwnedStreams {
  private closing?: Promise<void>;
  private readonly finishers: Set<Stop> = new Set<Stop>();
  private readonly hid: boolean;

  constructor(hid: boolean = false) { this.hid = hid; }

  watch<T>(start: Start<T>, signal?: AbortSignal, capacity?: number): EventStream<T> {
    return nativeStream<T>((sink: EventSink<T>): Stop => {
      if (this.closing !== undefined) {
        throw this.hid ? new HidDisconnectedError('HID device closed') : new DisconnectedError('Channel closed');
      }
      const stop = start(sink);
      let stopping: Promise<void> | undefined;
      const dispose = (): Promise<void> => {
        if (stopping === undefined) {
          this.finishers.delete(finish);
          stopping = Promise.resolve().then(() => stop());
        }
        return stopping;
      };
      const finish = async (): Promise<void> => {
        try {
          await dispose();
        } finally {
          sink.finish();
        }
      };
      this.finishers.add(finish);
      return dispose;
    }, signal, capacity, this.hid);
  }

  close(closeNative: Stop): Promise<void> {
    if (this.closing === undefined) {
      this.closing = Promise.resolve().then(() => closeNative()).finally(async (): Promise<void> => {
        await Promise.all(Array.from(this.finishers, (finish: Stop): Promise<void> => finish()));
      });
    }
    return this.closing;
  }
}
