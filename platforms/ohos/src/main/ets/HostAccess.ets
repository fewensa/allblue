import { abilityAccessCtrl, common, Permissions } from '@kit.AbilityKit';
import { AccessState, BridgeStatus, deadline, mapKitError } from './BridgeStatus';
import { AllblueBleBridge } from './AllblueBleBridge';
import { AllblueClassicBridge } from './AllblueClassicBridge';
import { AllblueNetBridge } from './AllblueNetBridge';
import { AllblueUsbBridge } from './AllblueUsbBridge';
import { AllblueSerialBridge } from './AllblueSerialBridge';
import type { HostRequest } from './HostProtocol';

export class HostAccess {
  private readonly context: common.ApplicationContext;
  private readonly manager: abilityAccessCtrl.AtManager;
  private ui?: WeakRef<common.UIAbilityContext>;
  private prompting: boolean = false;
  private readonly ble: AllblueBleBridge;
  private readonly classic: AllblueClassicBridge;
  private readonly net: AllblueNetBridge;
  private readonly usb: AllblueUsbBridge;
  private readonly serial: AllblueSerialBridge;

  constructor(context: common.ApplicationContext, ble: AllblueBleBridge, classic: AllblueClassicBridge,
    net: AllblueNetBridge, usb: AllblueUsbBridge, serial: AllblueSerialBridge) {
    this.context = context;
    this.manager = abilityAccessCtrl.createAtManager();
    this.ble = ble;
    this.classic = classic;
    this.net = net;
    this.usb = usb;
    this.serial = serial;
  }

  setUiAbilityContext(context?: common.UIAbilityContext): void {
    this.ui = context === undefined ? undefined : new WeakRef<common.UIAbilityContext>(context);
  }

  clearUiAbilityContext(context: common.UIAbilityContext): void {
    if (this.ui?.deref() === context) this.ui = undefined;
  }

  async access(r: HostRequest): Promise<AccessState> {
    const interactive = (r.flags & 1) !== 0;
    try {
      switch (r.arg0) {
        case 1:
        case 2:
          return await this.bluetooth(r.arg0, r.arg1, r.text, interactive, r.timeoutMs);
        case 3:
        case 6:
          if (!this.usb.supported()) return AccessState.Unsupported;
          if (r.text.length === 0) return r.arg1 === 1 ? AccessState.Ready : AccessState.SelectionNeeded;
          await deadline(this.usb.right(r.text, interactive), r.timeoutMs, 'USB authorization timed out');
          return AccessState.Ready;
        case 4:
          if (!this.serial.supported() && !this.usb.supported()) return AccessState.Unsupported;
          if (r.text.length === 0) return r.arg1 === 1 ? AccessState.Ready : AccessState.SelectionNeeded;
          if ((await this.serial.list()).some((device) => device.id === r.text)) {
            await deadline(this.serial.access(r.text, interactive), r.timeoutMs, 'Serial authorization timed out');
          } else {
            // On API 12 the Rust USB-serial driver uses the same device IDs
            // and permission grant as the USB transport.
            await deadline(this.usb.right(r.text, interactive), r.timeoutMs, 'USB serial authorization timed out');
          }
          return AccessState.Ready;
        case 5:
          if (!this.net.supported()) return AccessState.Unsupported;
          if (!this.granted('ohos.permission.INTERNET') || !this.granted('ohos.permission.GET_NETWORK_INFO')) {
            return AccessState.MissingConfiguration;
          }
          return AccessState.Ready;
        default:
          return AccessState.Unsupported;
      }
    } catch (error) {
      switch (mapKitError(error as Error).status) {
        case BridgeStatus.Permission:
          return interactive ? AccessState.Denied : AccessState.PermissionNeeded;
        case BridgeStatus.Timeout:
          return AccessState.Timeout;
        case BridgeStatus.Cancelled:
          return AccessState.Cancelled;
        case BridgeStatus.Unsupported:
          return AccessState.Unsupported;
        case BridgeStatus.NotFound:
          return AccessState.Unavailable;
        default:
          return AccessState.Unknown;
      }
    }
  }

  wifiPeerAddressAllowed(): boolean {
    try {
      return this.granted('ohos.permission.GET_WIFI_PEERS_MAC');
    } catch (_error) {
      return false;
    }
  }

  private granted(permission: Permissions): boolean {
    return this.manager.checkAccessTokenSync(this.context.applicationInfo.accessTokenId, permission) ===
      abilityAccessCtrl.GrantStatus.PERMISSION_GRANTED;
  }

  private async bluetooth(transport: number, operation: number, id: string, interactive: boolean,
    timeoutMs: number): Promise<AccessState> {
    if (transport === 1 ? !this.ble.supported() : !this.classic.supported()) return AccessState.Unsupported;
    const permission: Permissions = 'ohos.permission.ACCESS_BLUETOOTH';
    if (!this.granted(permission)) {
      if (!interactive || this.prompting) return AccessState.PermissionNeeded;
      const ui = this.ui?.deref();
      if (ui === undefined) return AccessState.RequiresOperation;
      if (timeoutMs === 0) return AccessState.Timeout;
      this.prompting = true;
      const request = Promise.resolve().then(() => this.manager.requestPermissionsFromUser(ui, [permission]))
        .finally(() => { this.prompting = false; });
      const result = await deadline(request, timeoutMs, 'Bluetooth permission request timed out');
      if (result.authResults[0] !== abilityAccessCtrl.GrantStatus.PERMISSION_GRANTED) return AccessState.Denied;
    }
    const state = this.ble.state();
    if (state === 3) return AccessState.PoweredOff;
    if (state === 2) return AccessState.Denied;
    if (operation === 4 && transport === 2) {
      if (id.length === 0) return AccessState.SelectionNeeded;
      if (!this.classic.list().some((device) => device.id === id)) {
        if (!interactive) return AccessState.PairingNeeded;
        await this.classic.pair(id, timeoutMs);
      }
    }
    return AccessState.Ready;
  }
}
