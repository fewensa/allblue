import { HidNotFoundError, HidUnsupportedError, type ALLBlueHidInfo, type HidDiscoverOptions, type HidSignalOptions } from "./hid_types.js";
import { getWebHid, mapWebHidError, toHidInfo, type WebHidHostLike, type WebHidDeviceLike, type WebHidConnectionEvent } from "./web_hid_types.js";

type Emit = (device: WebHidDeviceLike) => void;

class Discovery {
  private observers = new Set<(active: boolean) => void>();
  private arrivals: { members: Set<Emit>; event: (e: WebHidConnectionEvent) => void } | undefined;
  private chooser: { members: Set<Emit>; result: Promise<WebHidDeviceLike[]> } | undefined;
  constructor(private host: WebHidHostLike) {}
  get active() { return !!this.arrivals || (this.chooser?.members.size ?? 0) > 0; }

  private notify(previous: boolean) {
    if (previous !== this.active) for (const update of this.observers) update(this.active);
  }
  watch({ signal }: HidSignalOptions) {
    let stop = () => {};
    return new ReadableStream<boolean>({
      start: sink => {
        if (signal?.aborted) return sink.close();
        const update = (value: boolean) => sink.enqueue(value);
        const abort = () => { stop(); sink.close(); };
        stop = () => { this.observers.delete(update); signal?.removeEventListener("abort", abort); };
        this.observers.add(update);
        signal?.addEventListener("abort", abort, { once: true });
        update(this.active);
      },
      cancel() { stop(); },
    });
  }
  listen(emit: Emit) {
    const { host } = this;
    if (!host.addEventListener || !host.removeEventListener) throw new HidUnsupportedError("WebHID arrival monitoring is unavailable");
    if (!this.arrivals) {
      const previous = this.active;
      const members = new Set<Emit>();
      const event = (e: WebHidConnectionEvent) => { for (const member of members) member(e.device); };
      host.addEventListener("connect", event);
      this.arrivals = { members, event };
      this.notify(previous);
    }
    const session = this.arrivals;
    session.members.add(emit);
    return () => {
      if (!session.members.delete(emit) || session.members.size) return;
      host.removeEventListener!("connect", session.event);
      this.arrivals = undefined;
      this.notify(true);
    };
  }
  choose(emit: Emit) {
    if (!this.host.requestDevice) throw new HidUnsupportedError("WebHID selection is unavailable");
    const previous = this.active;
    if (!this.chooser) {
      const session = { members: new Set<Emit>(), result: this.host.requestDevice({ filters: [] }) };
      this.chooser = session;
      // A browser chooser cannot be cancelled by the SDK. Keep its promise so
      // new demand can reuse the existing chooser if its last subscriber left.
      const settled = () => {
        if (this.chooser !== session) return;
        const wasActive = this.active;
        this.chooser = undefined;
        this.notify(wasActive);
      };
      void session.result.then(settled, settled);
    }
    const session = this.chooser;
    session.members.add(emit);
    this.notify(previous);
    return { result: session.result, release: () => {
      const wasActive = this.active;
      session.members.delete(emit);
      this.notify(wasActive);
    }};
  }
}
const hosts = new WeakMap<WebHidHostLike, Discovery>();
export function webHidDiscovery(host = getWebHid()) {
  if (!(host.addEventListener && host.removeEventListener) && typeof host.requestDevice !== "function") {
    throw new HidUnsupportedError("Browser has no WebHID discovery provider");
  }
  let discovery = hosts.get(host);
  if (!discovery) { discovery = new Discovery(host); hosts.set(host, discovery); }
  return discovery;
}

export function discoverWebHid({ filter, signal, interactive }: HidDiscoverOptions) {
  let stop = () => {};
  return new ReadableStream<ALLBlueHidInfo>({
    start(sink) {
      if (signal?.aborted) return sink.close();
      let done = false;
      let release = () => {};
      const finish = (error?: unknown) => {
        if (done) return;
        stop();
        if (error === undefined) sink.close();
        else sink.error(error);
      };
      const abort = () => finish();
      stop = () => { done = true; signal?.removeEventListener("abort", abort); release(); };
      signal?.addEventListener("abort", abort, { once: true });
      const emit = (device: WebHidDeviceLike) => {
        if (done) return;
        try {
          const info = toHidInfo(device);
          if (!filter || filter(info)) sink.enqueue(info);
        } catch (error) { finish(error); }
      };
      try {
        const host = getWebHid(), discovery = webHidDiscovery(host);
        if (interactive) {
          const chooser = discovery.choose(emit);
          release = chooser.release;
          void chooser.result.then(rows => {
            if (!rows.length) return finish(new HidNotFoundError("No HID device selected"));
            rows.forEach(emit);
            finish();
          }, err => finish(mapWebHidError(err, "WebHID selection failed")));
        } else {
          release = discovery.listen(emit);
          void host.getDevices().then(rows => rows.forEach(emit),
            err => finish(mapWebHidError(err, "WebHID discovery failed")));
        }
        if (done) release();
      } catch (error) { finish(error); }
    },
    cancel() { stop(); },
  });
}
