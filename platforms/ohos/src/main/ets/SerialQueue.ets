import { BridgeError, BridgeStatus, mapKitError } from './BridgeStatus';

type Transfer = () => Promise<number>;

interface Entry {
  run: Transfer;
  resolve: (count: number) => void;
  reject: (error: BridgeError) => void;
}

// One kit operation in flight. Closing wakes every waiter immediately and
// ignores a kit completion that races with close.
export class SerialQueue {
  private entries: Entry[] = [];
  private active?: Entry;
  private terminal?: BridgeError;

  submit(run: Transfer): Promise<number> {
    return new Promise<number>((resolve, reject) => {
      if (this.terminal !== undefined) {
        reject(this.terminal);
        return;
      }
      if (this.entries.length >= 64) {
        reject(new BridgeError(BridgeStatus.Busy, 'Pending transfer queue is full'));
        return;
      }
      this.entries.push({ run: run, resolve: resolve, reject: reject });
      this.drain();
    });
  }

  cancel(): void {
    const error = new BridgeError(BridgeStatus.Cancelled, 'Platform transfer cancelled');
    this.active?.reject(error);
    for (const entry of this.entries) entry.reject(error);
    this.entries = [];
  }

  close(error: BridgeError): void {
    if (this.terminal !== undefined) return;
    this.terminal = error;
    this.active?.reject(error);
    for (const entry of this.entries) entry.reject(error);
    this.entries = [];
  }

  private drain(): void {
    if (this.active !== undefined || this.terminal !== undefined) return;
    const entry = this.entries.shift();
    if (entry === undefined) return;
    this.active = entry;
    this.run(entry);
  }

  private async run(entry: Entry): Promise<void> {
    try {
      const result = await entry.run();
      if (this.terminal === undefined) entry.resolve(result);
    } catch (error) {
      if (this.terminal === undefined) entry.reject(mapKitError(error as Error));
    } finally {
      this.active = undefined;
      this.drain();
    }
  }
}
