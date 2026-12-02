export function events(target, names) {
  const slots = new Map();
  for (const name of names) {
    const set = new Set();
    slots.set(name, set);
    target["on" + name] = listener => set.add(listener);
    target["off" + name] = listener => set.delete(listener);
  }
  target.emit = (name, value) => slots.get(name).forEach(fn => fn(value));
  target.listeners = () => [...slots.values()].reduce((sum, set) => sum + set.size, 0);
  return target;
}
export function fixture() {
  const tcp = [], udp = [];
  const api = {
    createTCPSocket() {
      const socket = events({
        writes: [], closes: 0,
        connect(options) { this.options = options; queueMicrotask(() => this.emit("Connect")); },
        write(bytes) { this.writes.push(new Uint8Array(bytes)); },
        close() { this.closes++; this.emit("Close"); },
      }, ["Message", "Close", "Error", "Connect"]);
      tcp.push(socket);
      return socket;
    },
    createUDPSocket() {
      const socket = events({
        sends: [], closes: 0,
        bind(port) { this.port = port; return port || 1; },
        setBroadcast(enabled) { this.broadcast = enabled; },
        send(options) { this.sends.push(options); },
        close() { this.closes++; this.emit("Close"); },
      }, ["Message", "Close", "Error"]);
      udp.push(socket);
      return socket;
    },
  };
  return { api, tcp, udp };
}
export const tick = () => new Promise(resolve => setImmediate(resolve));
export const bytes = (...values) => Uint8Array.from(values);
export const message = (...values) => ({ message: bytes(...values).buffer });
