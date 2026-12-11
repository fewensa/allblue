import { BridgeError, BridgeStatus } from './BridgeStatus';

interface Waiter<T> {
  resolve: (value: T) => void;
  reject: (error: BridgeError) => void;
  timer: number;
}

export class ScanComplete extends BridgeError {
  constructor() {
    super(BridgeStatus.Ok, 'Discovery finished');
  }
}

export class EventQueue<T> {
  private entries: T[] = [];
  private waiters: Waiter<T>[] = [];
  private terminal?: BridgeError;
  private readonly capacity: number;

  constructor(capacity: number = 128) {
    this.capacity = capacity;
  }

  push(value: T): void {
    if (this.terminal !== undefined) return;
    const waiter = this.waiters.shift();
    if (waiter !== undefined) {
      clearTimeout(waiter.timer);
      waiter.resolve(value);
    } else {
      if (this.entries.length >= this.capacity) this.entries.shift();
      this.entries.push(value);
    }
  }

  next(timeoutMs: number): Promise<T> {
    const value = this.entries.shift();
    if (value !== undefined) return Promise.resolve(value);
    if (this.terminal !== undefined) return Promise.reject(this.terminal);
    const expired = new BridgeError(BridgeStatus.Timeout, 'No pending platform event');
    if (timeoutMs === 0) return Promise.reject(expired);
    return new Promise<T>((resolve, reject) => {
      const waiter: Waiter<T> = {
        resolve: resolve,
        reject: reject,
        timer: setTimeout(() => {
          const index = this.waiters.indexOf(waiter);
          if (index >= 0) this.waiters.splice(index, 1);
          reject(expired);
        }, timeoutMs)
      };
      this.waiters.push(waiter);
    });
  }

  finish(): void {
    if (this.terminal !== undefined) return;
    this.terminal = new ScanComplete();
    this.wake(this.terminal);
  }

  cancel(): void {
    this.wake(new BridgeError(BridgeStatus.Cancelled, 'Platform wait cancelled'));
  }

  close(error: BridgeError): void {
    this.terminal = error;
    this.entries = [];
    this.wake(error);
  }

  private wake(error: BridgeError): void {
    const waiters = this.waiters;
    this.waiters = [];
    for (const waiter of waiters) {
      clearTimeout(waiter.timer);
      waiter.reject(error);
    }
  }
}

export interface ScanSession<T> {
  events: EventQueue<T>;
  close: () => void;
}
