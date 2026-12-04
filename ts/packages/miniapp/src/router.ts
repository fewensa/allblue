import { BusyError } from "@allbluex/core";
import type { MiniAppBleApi, ValueEvent } from "./host.js";

interface Receiver {
  value(event: ValueEvent): void;
  disconnected(): void;
  mtuChanged(value: number): void;
}
class Router {
  private receivers = new Map<string, Receiver>();
  private reserved = new Set<string>();
  private values = false;
  private states = false;
  private mtus = false;
  constructor(private api: MiniAppBleApi) {}
  reserve(id: string) {
    if (this.reserved.has(id)) throw new BusyError("Device already has an open connection");
    this.reserved.add(id);
  }
  private value = (event: ValueEvent) => this.receivers.get(event.deviceId)?.value(event);
  private state = (event: { deviceId: string; connected: boolean }) => {
    if (!event.connected) this.receivers.get(event.deviceId)?.disconnected();
  };
  private mtu = (event: { deviceId: string; mtu: number }) => this.receivers.get(event.deviceId)?.mtuChanged(event.mtu);
  attach(id: string, receiver: Receiver, android: boolean) {
    this.receivers.set(id, receiver);
    if (!this.values && this.api.onBLECharacteristicValueChange) {
      this.api.onBLECharacteristicValueChange(this.value);
      this.values = true;
    }
    if (!this.states && this.api.onBLEConnectionStateChange) {
      this.api.onBLEConnectionStateChange(this.state);
      this.states = true;
    }
    if (android && !this.mtus && this.api.onBLEMTUChange) {
      this.api.onBLEMTUChange(this.mtu);
      this.mtus = true;
    }
  }
  release(id: string) {
    this.reserved.delete(id);
    this.receivers.delete(id);
    if (this.receivers.size) return;
    if (this.values && this.api.offBLECharacteristicValueChange) {
      this.api.offBLECharacteristicValueChange(this.value);
      this.values = false;
    }
    if (this.states && this.api.offBLEConnectionStateChange) {
      this.api.offBLEConnectionStateChange(this.state);
      this.states = false;
    }
    if (this.mtus && this.api.offBLEMTUChange) {
      this.api.offBLEMTUChange(this.mtu);
      this.mtus = false;
    }
  }
}
const routers = new WeakMap<MiniAppBleApi, Router>();
export function router(api: MiniAppBleApi) {
  let instance = routers.get(api);
  if (!instance) { instance = new Router(api); routers.set(api, instance); }
  return instance;
}
