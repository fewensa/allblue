import { AbortSignal } from './Cancellation';
import { BusyError, InternalError } from './Errors';

export interface StreamRead<T> {
  readonly done: boolean;
  readonly value?: T;
}
export interface StreamListener<T> {
  onData(value: T): void;
  onError?(error: Error): void;
  onClose?(): void;
}
export interface StreamSubscription { cancel(): Promise<void> }
export interface EventSink<T> {
  push(value: T): void;
  finish(): void;
  fail(error: Error): void;
  readonly done: boolean;
}
interface PendingRead<T> {
  resolve(result: StreamRead<T>): void;
  reject(error: Error): void;
}

export class CallbackSink<T> implements EventSink<T> {
  private readonly onPush: (value: T) => void;
  private readonly onFinish: () => void;
  private readonly onFail: (error: Error) => void;
  private readonly isDone: () => boolean;

  constructor(onPush: (value: T) => void, onFinish: () => void, onFail: (error: Error) => void, isDone: () => boolean) {
    this.onPush = onPush;
    this.onFinish = onFinish;
    this.onFail = onFail;
    this.isDone = isDone;
  }
  get done(): boolean { return this.isDone(); }
  push(value: T): void { this.onPush(value); }
  finish(): void { this.onFinish(); }
  fail(error: Error): void { this.onFail(error); }
}

export type Stop = () => Promise<void>;
export type Start<T> = (sink: EventSink<T>) => Stop;

/** A single-consumer event stream. Each call to watch gets its own subscription. */
export class EventStream<T> {
  private readonly queue: T[] = [];
  private readonly pending: PendingRead<T>[] = [];
  private readonly capacity: number;
  private readonly signal?: AbortSignal;
  private stop?: Stop;
  private stopping?: Promise<void>;
  private closed: boolean = false;
  private locked: boolean = false;
  private failure?: Error;
  private readonly onAbort: () => void = (): void => this.finish();

  constructor(start: Start<T>, signal?: AbortSignal, capacity: number = 256) {
    if (!Number.isSafeInteger(capacity) || capacity < 1) throw new RangeError('queueCapacity must be positive');
    this.capacity = capacity;
    this.signal = signal;
    if (signal?.aborted) {
      this.finish();
      return;
    }
    signal?.addEventListener('abort', this.onAbort);
    try {
      const sink = new CallbackSink<T>((value: T): void => this.push(value), () => this.finish(),
        (error: Error): void => this.fail(error), () => this.closed);
      this.stop = start(sink);
      if (this.closed) this.stopSoon();
    } catch (error) {
      this.fail(error instanceof Error ? error : new InternalError(String(error)));
    }
  }

  get done(): boolean { return this.closed; }

  private push(value: T): void {
    if (this.closed) return;
    const waiter = this.pending.shift();
    if (waiter !== undefined) {
      waiter.resolve({ done: false, value: value });
    } else if (this.queue.length < this.capacity) {
      this.queue.push(value);
    }
  }

  private finish(): void {
    if (this.closed) return;
    this.closed = true;
    const end: StreamRead<T> = { done: true };
    for (const waiter of this.pending.splice(0)) waiter.resolve(end);
    this.stopSoon();
  }

  private fail(error: Error): void {
    if (this.closed) return;
    this.closed = true;
    this.failure = error;
    this.queue.length = 0;
    for (const waiter of this.pending.splice(0)) waiter.reject(error);
    this.stopSoon();
  }

  getReader(): EventReader<T> {
    if (this.locked) throw new BusyError('Stream already has a reader');
    this.locked = true;
    return new EventReader<T>(() => this.readNext(), () => this.cancel());
  }

  listen(listener: StreamListener<T>): StreamSubscription {
    const reader = this.getReader();
    this.deliver(reader, listener).catch((): void => {});
    return reader;
  }

  cancel(): Promise<void> {
    this.queue.length = 0;
    this.finish();
    return this.stopNative();
  }

  private readNext(): Promise<StreamRead<T>> {
    if (this.failure !== undefined) return Promise.reject(this.failure);
    if (this.queue.length !== 0) {
      const result: StreamRead<T> = { done: false, value: this.queue.shift() };
      return Promise.resolve(result);
    }
    if (this.closed) {
      const end: StreamRead<T> = { done: true };
      return Promise.resolve(end);
    }
    return new Promise<StreamRead<T>>((resolve, reject) => {
      const waiter: PendingRead<T> = { resolve: resolve, reject: reject };
      this.pending.push(waiter);
    });
  }

  private async deliver(reader: EventReader<T>, listener: StreamListener<T>): Promise<void> {
    try {
      for (;;) {
        const item = await reader.read();
        if (item.done) break;
        if (item.value !== undefined) listener.onData(item.value);
      }
    } catch (error) {
      await this.cancel().catch((): void => {});
      listener.onError?.(error instanceof Error ? error : new InternalError(String(error)));
      return;
    }
    listener.onClose?.();
  }

  private stopSoon(): void { this.stopNative().catch((): void => {}); }

  private stopNative(): Promise<void> {
    this.signal?.removeEventListener('abort', this.onAbort);
    const stop = this.stop;
    if (stop !== undefined && this.stopping === undefined) {
      this.stopping = Promise.resolve().then(() => stop());
    }
    return this.stopping ?? Promise.resolve();
  }
}

export class EventReader<T> implements StreamSubscription {
  private readonly readValue: () => Promise<StreamRead<T>>;
  private readonly stop: () => Promise<void>;
  constructor(readValue: () => Promise<StreamRead<T>>, stop: () => Promise<void>) {
    this.readValue = readValue;
    this.stop = stop;
  }
  read(): Promise<StreamRead<T>> { return this.readValue(); }
  cancel(): Promise<void> { return this.stop(); }
}

export class ChannelWritable {
  private readonly send: (bytes: Uint8Array) => Promise<void>;
  private readonly stop: () => Promise<void>;
  constructor(send: (bytes: Uint8Array) => Promise<void>, stop: () => Promise<void>) {
    this.send = send;
    this.stop = stop;
  }
  getWriter(): ChannelWritable { return this; }
  write(bytes: Uint8Array): Promise<void> { return this.send(bytes); }
  close(): Promise<void> { return this.stop(); }
  abort(): Promise<void> { return this.stop(); }
}
