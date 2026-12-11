import { common } from '@kit.AbilityKit';
import native from 'liballblue_ohos_napi.so';
import { AllblueBleBridge, BleSession } from './AllblueBleBridge';
import { AllblueClassicBridge, ClassicSession } from './AllblueClassicBridge';
import { AllblueHidBridge } from './AllblueHidBridge';
import { AllblueNetBridge, NetworkLease } from './AllblueNetBridge';
import { AllblueSerialBridge, SerialSession } from './AllblueSerialBridge';
import { AllblueUsbBridge, UsbSession } from './AllblueUsbBridge';
import { BridgeError, BridgeStatus, deadline, mapKitError } from './BridgeStatus';
import { ScanComplete } from './EventQueue';
import type { ScanSession } from './EventQueue';
import { HostAccess } from './HostAccess';
import { HostOperation as Op, jsonReply, reply, uuidBytes, uuidText } from './HostProtocol';
import type { HostComplete, HostReply, HostRequest } from './HostProtocol';

class HostScan {
  readonly next: (timeoutMs: number) => Promise<HostReply>;
  readonly cancel: () => void;
  readonly close: () => void;

  constructor(next: (timeoutMs: number) => Promise<HostReply>, cancel: () => void, close: () => void) {
    this.next = next;
    this.cancel = cancel;
    this.close = close;
  }
}

type HostResource = HostScan | BleSession | ClassicSession | UsbSession | SerialSession | NetworkLease;

export class AllblueOhosHost {
  private static installed?: AllblueOhosHost;
  private readonly ble: AllblueBleBridge = new AllblueBleBridge();
  private readonly classic: AllblueClassicBridge = new AllblueClassicBridge();
  private readonly usb: AllblueUsbBridge = new AllblueUsbBridge();
  private readonly serial: AllblueSerialBridge = new AllblueSerialBridge();
  private readonly net: AllblueNetBridge = new AllblueNetBridge();
  private readonly hid: AllblueHidBridge = new AllblueHidBridge(this.usb);
  private readonly access: HostAccess;
  private readonly handles: Map<number, HostResource> = new Map<number, HostResource>();
  private nextHandle: number = 1;

  private constructor(context: common.ApplicationContext) {
    this.access = new HostAccess(context, this.ble, this.classic, this.net, this.usb, this.serial);
  }

  static install(context: common.Context): AllblueOhosHost {
    if (AllblueOhosHost.installed !== undefined) return AllblueOhosHost.installed;
    const host = new AllblueOhosHost(context.getApplicationContext());
    native.registerHost((request: HostRequest, complete: HostComplete) => {
      host.dispatch(request, complete);
    }, host.capabilities());
    AllblueOhosHost.installed = host;
    return host;
  }

  setUiAbilityContext(context?: common.UIAbilityContext): void {
    this.access.setUiAbilityContext(context);
  }

  clearUiAbilityContext(context: common.UIAbilityContext): void {
    this.access.clearUiAbilityContext(context);
  }

  private capabilities(): number {
    let mask = 0;
    if (this.ble.supported()) mask |= 1;
    if (this.classic.supported()) mask |= 2;
    if (this.usb.supported()) {
      mask |= 4;
      if (this.usb.supportsInterrupt()) mask |= 8;
    }
    if (this.serial.supported()) mask |= 16;
    if (this.net.supported()) mask |= 32;
    return mask;
  }

  private async dispatch(r: HostRequest, complete: HostComplete): Promise<void> {
    try {
      const result = await this.execute(r);
      if (!complete(result) && this.opensHandle(r.operation)) {
        // The native caller can time out while the platform is opening a
        // device or awaiting a permission dialog.
        await this.close(result.value);
      }
    } catch (error) {
      const failure = mapKitError(error as Error);
      complete({ status: failure.status, value: 0, message: failure.message });
    }
  }

  private async execute(r: HostRequest): Promise<HostReply> {
    switch (r.operation) {
      case Op.Probe: return reply(this.capabilities());
      case Op.Access: return reply(await this.access.access(r));
      case Op.Close:
        if (!this.handles.has(r.handle)) throw this.invalidHandle();
        await this.close(r.handle);
        return reply();
      case Op.Cancel: {
        const handle = this.handles.get(r.handle);
        if (handle === undefined) throw this.invalidHandle();
        handle.cancel();
        return reply();
      }
      case Op.ScanNext: return this.scanHandle(r.handle).next(r.timeoutMs);
      case Op.BleState: return reply(this.ble.state());
      case Op.BleList: return jsonReply(JSON.stringify(this.ble.list()));
      case Op.BleScan: return this.scan(this.ble.scan());
      case Op.BleConnect: return this.store(await this.ble.connect(r.text, r.arg0, r.timeoutMs));
      case Op.BleServices: return jsonReply(JSON.stringify(this.bleHandle(r.handle).services()));
      case Op.BleMtu: return reply(this.bleHandle(r.handle).mtu());
      case Op.BleSubscribe:
        await this.bleHandle(r.handle).subscribe(uuidText(r.uuid), r.timeoutMs, r.text);
        return reply();
      case Op.BleNotifyNext: {
        const item = await this.bleHandle(r.handle).notifications.next(r.timeoutMs);
        return reply(0, item.data, uuidBytes(item.uuid));
      }
      case Op.BleRead: return reply(0, await this.bleHandle(r.handle).read(uuidText(r.uuid), r.readLimit, r.timeoutMs, r.text));
      case Op.BleWrite: return reply(await this.bleHandle(r.handle).write(uuidText(r.uuid), r.data, (r.flags & 1) !== 0, r.timeoutMs, r.text));
      case Op.BleRssi: return reply(await this.bleHandle(r.handle).rssi(r.timeoutMs));
      case Op.ClassicList: return jsonReply(JSON.stringify(this.classic.list()));
      case Op.ClassicScan: return this.scan(this.classic.scan());
      case Op.ClassicPair: await this.classic.pair(r.text, r.timeoutMs); return reply();
      case Op.ClassicConnect:
        return this.store(await this.classic.connect(r.text, uuidText(r.uuid), r.arg0, (r.flags & 1) !== 0, r.timeoutMs));
      case Op.ClassicRead: return reply(0, await this.classicHandle(r.handle).read(r.readLimit, r.timeoutMs));
      case Op.ClassicWrite: return reply(await this.classicHandle(r.handle).write(r.data, r.timeoutMs));
      case Op.UsbList: return jsonReply(JSON.stringify(this.usb.list()));
      case Op.UsbRight:
        await deadline(this.usb.right(r.text, (r.flags & 1) !== 0), r.timeoutMs, 'USB authorization timed out');
        return reply();
      case Op.UsbConnect: return this.store(this.usb.connect(r.text));
      case Op.UsbClaim: this.usbHandle(r.handle).claim(r.arg0, r.arg1); return reply();
      case Op.UsbRelease: this.usbHandle(r.handle).release(r.arg0); return reply();
      case Op.UsbSetConfiguration: this.usbHandle(r.handle).setConfiguration(r.arg0); return reply();
      case Op.UsbControl: {
        const session = this.usbHandle(r.handle);
        const report = this.hid.controlReport(session, r.arg0, r.arg1, r.arg2, r.arg3, r.data, r.readLimit, r.timeoutMs);
        const result = await (report ?? session.control(r.arg0, r.arg1, r.arg2, r.arg3, r.data, r.readLimit, r.timeoutMs));
        return reply(result.data === undefined ? result.length : 0, result.data);
      }
      case Op.UsbBulk: {
        const result = await this.usbHandle(r.handle).bulk(r.arg0, r.data, r.readLimit, r.timeoutMs);
        return reply(result.data === undefined ? result.length : 0, result.data);
      }
      case Op.UsbInterrupt: {
        const result = await this.hid.interrupt(this.usbHandle(r.handle), r.arg0, r.data, r.readLimit, r.timeoutMs);
        return reply(result.data === undefined ? result.length : 0, result.data);
      }
      case Op.SerialList: return jsonReply(JSON.stringify(await this.serial.list()));
      case Op.SerialOpen: return this.store(await this.serial.open(r.text, r.arg0, r.arg1, r.arg2, r.arg3, r.flags));
      case Op.SerialRead: return reply(0, await this.serialHandle(r.handle).read(r.readLimit, r.timeoutMs));
      case Op.SerialWrite: return reply(await this.serialHandle(r.handle).write(r.data, r.timeoutMs));
      case Op.SerialControl: return this.serialHandle(r.handle).control();
      case Op.NetBindProcess: return this.store(await this.net.acquire(r.arg3));
      case Op.NetUnbindProcess: {
        const lease = this.handles.get(r.handle);
        if (!(lease instanceof NetworkLease)) throw this.invalidHandle();
        await this.close(r.handle);
        return reply();
      }
      case Op.NetWifiInfo: return jsonReply(JSON.stringify(await this.net.wifiInfo(this.access.wifiPeerAddressAllowed())));
      default: throw new BridgeError(BridgeStatus.Unsupported, 'Unknown OHOS host operation');
    }
  }

  private opensHandle(operation: Op): boolean {
    return operation === Op.BleScan || operation === Op.BleConnect || operation === Op.ClassicScan ||
      operation === Op.ClassicConnect || operation === Op.UsbConnect || operation === Op.SerialOpen ||
      operation === Op.NetBindProcess;
  }

  private store(resource: HostResource): HostReply {
    const id = this.nextHandle++;
    this.handles.set(id, resource);
    return reply(id);
  }

  private scan<T>(session: ScanSession<T>): HostReply {
    return this.store(new HostScan(
      async (timeoutMs: number): Promise<HostReply> => {
        try {
          return jsonReply(JSON.stringify(await session.events.next(timeoutMs)));
        } catch (error) {
          if (error instanceof ScanComplete) return reply(2);
          throw error as Error;
        }
      },
      () => session.events.cancel(), session.close));
  }

  private async close(handle: number): Promise<void> {
    const resource = this.handles.get(handle);
    if (resource === undefined) return;
    if (resource instanceof NetworkLease) await this.net.release(resource);
    else resource.close();
    this.handles.delete(handle);
  }

  private invalidHandle(): BridgeError {
    return new BridgeError(BridgeStatus.Disconnected, 'OHOS host handle is unavailable');
  }

  private scanHandle(id: number): HostScan {
    const handle = this.handles.get(id);
    if (!(handle instanceof HostScan)) throw this.invalidHandle();
    return handle;
  }

  private bleHandle(id: number): BleSession {
    const handle = this.handles.get(id);
    if (!(handle instanceof BleSession)) throw this.invalidHandle();
    return handle;
  }

  private classicHandle(id: number): ClassicSession {
    const handle = this.handles.get(id);
    if (!(handle instanceof ClassicSession)) throw this.invalidHandle();
    return handle;
  }

  private usbHandle(id: number): UsbSession {
    const handle = this.handles.get(id);
    if (!(handle instanceof UsbSession)) throw this.invalidHandle();
    return handle;
  }

  private serialHandle(id: number): SerialSession {
    const handle = this.handles.get(id);
    if (!(handle instanceof SerialSession)) throw this.invalidHandle();
    return handle;
  }
}
