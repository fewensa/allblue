import { InvalidArgumentError, PacketTooBigError } from "./errors.js";

export function size(value: number, min = 0) {
  if (!Number.isSafeInteger(value) || value < min) throw new InvalidArgumentError("Invalid byte count");
  return value;
}
export class Ring {
  private bytes: Uint8Array;
  private head = 0;
  length = 0;
  constructor(capacity: number) { this.bytes = new Uint8Array(size(capacity, 1)); }
  clear() { this.head = this.length = 0; }
  append(data: Uint8Array) {
    const capacity = this.bytes.length;
    const tail = (this.head + this.length) % capacity;
    const incoming = data.subarray(-capacity);
    const first = Math.min(capacity - tail, incoming.length);
    this.bytes.set(incoming.subarray(0, first), tail);
    this.bytes.set(incoming.subarray(first), 0);
    const total = this.length + incoming.length;
    this.head = (this.head + Math.max(0, total - capacity)) % capacity;
    this.length = Math.min(total, capacity);
  }
  take(limit: number) {
    const out = new Uint8Array(Math.min(size(limit), this.length));
    const first = Math.min(this.bytes.length - this.head, out.length);
    out.set(this.bytes.subarray(this.head, this.head + first));
    out.set(this.bytes.subarray(0, out.length - first), first);
    this.head = (this.head + out.length) % this.bytes.length;
    this.length -= out.length;
    return out;
  }
}

export class DatagramQueue {
  private readonly queue: Uint8Array[] = [];
  private occupied = 0;

  constructor(private readonly capacity: number) { size(capacity, 1); }

  get length(): number { return this.queue.length; }

  append(data: Uint8Array): void {
    const bytes = Math.max(1, data.length);
    if (bytes > this.capacity) return;
    while (this.occupied + bytes > this.capacity) this.remove();
    this.queue.push(new Uint8Array(data));
    this.occupied += bytes;
  }

  take(limit: number): Uint8Array {
    size(limit);
    const packet = this.queue[0];
    if (!packet || limit === 0) return new Uint8Array();
    if (packet.length > limit) throw new PacketTooBigError("Read buffer is smaller than the datagram");
    this.remove();
    return packet;
  }

  clear(): void { this.queue.length = this.occupied = 0; }

  private remove(): void {
    const first = this.queue.shift();
    if (first) this.occupied -= Math.max(1, first.length);
  }
}
