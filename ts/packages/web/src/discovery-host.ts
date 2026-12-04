import type { ALLBlueDevice, SignalOptions, Transport } from "@allbluex/core";
import { getWebNavigator, type WebNavigatorLike } from "./web_types.js";

export type Source = "ble" | "usb" | "serial";
type Emit = (row: ALLBlueDevice) => void;
type Start = (emit: Emit, signal: AbortSignal) => void | Promise<void>;
interface Session {
  members: Set<Emit>;
  stop: AbortController;
  ready: Promise<void>;
  active: boolean;
}

// Keys are host USB/serial adapters and individual Bluetooth device handles.
class Host {
  private sessions = new Map<object, Session>();
  private active = { ble: 0, usb: 0, serial: 0 };
  private observers = new Set<() => void>();
  hasAdvertisementProvider = false;
  readonly chooser = { ble: {}, usb: {}, serial: {} };
  current(kind: Transport) {
    return kind === "all" ? Object.values(this.active).some(Boolean) : (this.active[kind as Source] ?? 0) > 0;
  }
  private change(kind: Source, amount: 1 | -1) {
    this.active[kind] += amount;
    for (const update of this.observers) update();
  }
  subscribe(key: object, kind: Source, member: Emit, start: Start, finite = false) {
    let source = this.sessions.get(key);
    if (!source) {
      const session: Session = { members: new Set([member]), stop: new AbortController(), ready: Promise.resolve(), active: false };
      source = session;
      this.sessions.set(key, session);
      const begin = () => {
        if (session.stop.signal.aborted || session.active) return;
        session.active = true;
        this.change(kind, 1);
      };
      try {
        const running = start(row => {
          if (!session.stop.signal.aborted) for (const emit of [...session.members]) emit(row);
        }, session.stop.signal);
        // A chooser starts synchronously. BLE observation starts after the host acknowledges it.
        if (!running || finite) begin();
        session.ready = Promise.resolve(running).then(() => { if (!finite) begin(); });
      } catch (error) { session.ready = Promise.reject(error); }
    } else source.members.add(member);
    const session = source;
    return {
      ready: session.ready,
      release: () => {
        if (!session.members.delete(member) || session.members.size) return;
        this.sessions.delete(key);
        session.stop.abort();
        if (session.active) this.change(kind, -1);
      },
    };
  }
  watch(kind: Transport, { signal }: SignalOptions) {
    let detach = () => {};
    return new ReadableStream<boolean>({
      start: sink => {
        if (signal?.aborted) return sink.close();
        let previous: boolean | undefined;
        const update = () => {
          const value = this.current(kind);
          if (previous !== value) { previous = value; sink.enqueue(value); }
        };
        const abort = () => { detach(); sink.close(); };
        detach = () => { this.observers.delete(update); signal?.removeEventListener("abort", abort); };
        this.observers.add(update);
        signal?.addEventListener("abort", abort, { once: true });
        update();
      },
      cancel() { detach(); },
    });
  }
}
const hosts = new WeakMap<WebNavigatorLike, Host>();
export function discoveryHost(nav = getWebNavigator()) {
  let host = hosts.get(nav);
  if (!host) { host = new Host(); hosts.set(nav, host); }
  return host;
}
