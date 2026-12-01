import type { CDPSession, Page } from "@playwright/test";

export const IVT_SERVICE_UUID = "0000ff00-0000-1000-8000-00805f9b34fb";
export const IVT_NOTIFY_UUID = "0000ff01-0000-1000-8000-00805f9b34fb";
export const IVT_WRITE_UUID = "0000ff02-0000-1000-8000-00805f9b34fb";
export const IVT_FLOW_UUID = "0000ff03-0000-1000-8000-00805f9b34fb";

export const FSC_SERVICE_UUID = "49535343-fe7d-4ae5-8fa9-9fafd205e455";
export const FSC_WRITE_UUID = "49535343-8841-43f4-a8d4-ecbe34729bb3";
export const FSC_NOTIFY_UUID = "49535343-1e4d-4bd9-ba61-23c647249616";

export const CUSTOM_SERVICE_UUID = "a11b0000-1000-4000-8000-00805f9b34fb";
export const CUSTOM_NOTIFY_UUID = "a11b0001-1000-4000-8000-00805f9b34fb";
export const CUSTOM_WRITE_UUID = "a11b0002-1000-4000-8000-00805f9b34fb";
export const CUSTOM_FLOW_UUID = "a11b0003-1000-4000-8000-00805f9b34fb";

export type BleTwinProfile =
  | "IvtFf00WithFf03"
  | "IvtFf00NoFf03"
  | "FscUart"
  | "CustomFlow1000";

export interface BleTwinStats {
  readonly profile: BleTwinProfile;
  readonly cccdOrder: readonly string[];
  readonly cccdOrderViolation: boolean;
  readonly creditViolation: boolean;
  readonly mtuViolation: boolean;
  readonly writtenChunkSizes: readonly number[];
  readonly receivedPayload: Uint8Array;
}

interface GattCharMeta {
  readonly characteristicId: string;
  readonly uuid: string;
}

export async function installBleNotificationBridge(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const registry = new Map<string, EventTarget>();
    (window as unknown as Record<string, unknown>).__ALLBLUE_BLE_CHARS__ = registry;
    (window as unknown as Record<string, unknown>).__ALLBLUE_DELIVER_GATT_NOTIFY__ = (
      uuid: string,
      bytes: number[],
    ) => {
      const char = registry.get(uuid.toLowerCase());
      if (!char) return false;
      const buf = new Uint8Array(bytes);
      const view = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
      Object.defineProperty(char, "value", {
        configurable: true,
        get: () => view,
      });
      char.dispatchEvent(new Event("characteristicvaluechanged"));
      return true;
    };

    const serviceCtor = (globalThis as unknown as Record<string, { prototype?: Record<string, unknown> }>)
      .BluetoothRemoteGATTService;
    const origGetChar = serviceCtor?.prototype?.getCharacteristic as
      | ((uuid: string | number) => Promise<{ uuid: string } & EventTarget>)
      | undefined;
    if (serviceCtor?.prototype && typeof origGetChar === "function") {
      serviceCtor.prototype.getCharacteristic = async function (uuid: string | number) {
        const ch = await origGetChar.call(this, uuid);
        if (ch && typeof ch.uuid === "string") {
          registry.set(ch.uuid.toLowerCase(), ch);
        }
        return ch;
      };
    }
  });
}

export class CdpBleTwinController {
  private readonly charsById = new Map<string, GattCharMeta>();
  private readonly handledPrompts = new Set<string>();
  private readonly cccdOrder: string[] = [];
  private readonly writtenChunks: Uint8Array[] = [];
  private readonly receivedBytes: number[] = [];

  private cccdOrderViolation = false;
  private creditViolation = false;
  private mtuViolation = false;
  private flowEnabled = false;
  private notifyEnabled = false;
  private peerCredits = 0;
  private currentMtu = 20;
  private echoEnabled = true;
  private opChain: Promise<void> = Promise.resolve();
  private deviceAddress = "";

  private constructor(
    private readonly page: Page,
    private readonly browserCdp: CDPSession,
    private readonly pageCdp: CDPSession,
    private readonly profile: BleTwinProfile,
  ) {}

  static async attach(
    page: Page,
    profile: BleTwinProfile,
    options: { echoEnabled?: boolean } = {},
  ): Promise<CdpBleTwinController> {
    const browser = page.context().browser();
    if (!browser) {
      throw new Error("Playwright Browser instance unavailable for BluetoothEmulation CDP");
    }
    const browserCdp = await browser.newBrowserCDPSession();
    const pageCdp = await page.context().newCDPSession(page);
    const ctrl = new CdpBleTwinController(page, browserCdp, pageCdp, profile);
    ctrl.echoEnabled = options.echoEnabled ?? true;
    await ctrl.setup();
    return ctrl;
  }

  private async setup(): Promise<void> {
    await this.browserCdp.send("BluetoothEmulation.enable", {
      state: "powered-on",
      leSupported: true,
    });
    await this.pageCdp.send("DeviceAccess.enable");

    const cfg = this.profileConfig();
    this.deviceAddress = cfg.address;
    this.currentMtu = cfg.initialMtu;

    await this.browserCdp.send("BluetoothEmulation.simulatePreconnectedPeripheral", {
      address: cfg.address,
      name: cfg.name,
      manufacturerData: [],
      knownServiceUuids: [cfg.serviceUuid],
    });

    const { serviceId } = await this.browserCdp.send("BluetoothEmulation.addService", {
      address: cfg.address,
      serviceUuid: cfg.serviceUuid,
    });

    for (const ch of cfg.characteristics) {
      const { characteristicId } = await this.browserCdp.send(
        "BluetoothEmulation.addCharacteristic",
        {
          serviceId,
          characteristicUuid: ch.uuid,
          properties: ch.properties,
        },
      );
      this.charsById.set(characteristicId, { characteristicId, uuid: ch.uuid.toLowerCase() });
      if (ch.properties.notify || ch.properties.indicate) {
        await this.browserCdp.send("BluetoothEmulation.addDescriptor", {
          characteristicId,
          descriptorUuid: "00002902-0000-1000-8000-00805f9b34fb",
        });
      }
    }

    this.pageCdp.on("DeviceAccess.deviceRequestPrompted", async event => {
      if (this.handledPrompts.has(event.id) || event.devices.length === 0) {
        return;
      }
      const chosen =
        event.devices.find(d => d.name === cfg.name) ?? event.devices[0];
      if (!chosen) {
        return;
      }
      this.handledPrompts.add(event.id);
      await this.pageCdp
        .send("DeviceAccess.selectPrompt", { id: event.id, deviceId: chosen.id })
        .catch(() => {});
    });

    this.browserCdp.on("BluetoothEmulation.gattOperationReceived", async event => {
      await this.browserCdp
        .send("BluetoothEmulation.simulateGATTOperationResponse", {
          address: event.address,
          type: event.type,
          code: 0,
        })
        .catch(() => {});
    });

    this.browserCdp.on("BluetoothEmulation.descriptorOperationReceived", async event => {
      await this.browserCdp
        .send("BluetoothEmulation.simulateDescriptorOperationResponse", {
          descriptorId: event.descriptorId,
          type: event.type,
          code: 0,
        })
        .catch(() => {});
    });

    this.browserCdp.on("BluetoothEmulation.characteristicOperationReceived", event => {
      this.opChain = this.opChain
        .then(() => this.handleCharacteristicOp(event))
        .catch(() => {});
    });
  }

  private profileConfig(): {
    address: string;
    name: string;
    serviceUuid: string;
    initialMtu: number;
    characteristics: Array<{
      uuid: string;
      properties: {
        notify?: boolean;
        indicate?: boolean;
        write?: boolean;
        writeWithoutResponse?: boolean;
      };
    }>;
  } {
    switch (this.profile) {
      case "IvtFf00WithFf03":
        return {
          address: "A1:1B:00:00:FF:03",
          name: "ALLBlue-IVT-FF03",
          serviceUuid: IVT_SERVICE_UUID,
          initialMtu: 182,
          characteristics: [
            { uuid: IVT_NOTIFY_UUID, properties: { notify: true } },
            { uuid: IVT_WRITE_UUID, properties: { writeWithoutResponse: true, write: true } },
            { uuid: IVT_FLOW_UUID, properties: { notify: true } },
          ],
        };
      case "IvtFf00NoFf03":
        return {
          address: "A1:1B:00:00:FF:00",
          name: "ALLBlue-IVT-NO-FF03",
          serviceUuid: IVT_SERVICE_UUID,
          initialMtu: 20,
          characteristics: [
            { uuid: IVT_NOTIFY_UUID, properties: { notify: true } },
            { uuid: IVT_WRITE_UUID, properties: { writeWithoutResponse: true, write: true } },
          ],
        };
      case "FscUart":
        return {
          address: "A1:1B:00:00:F5:C0",
          name: "ALLBlue-FSC-UART",
          serviceUuid: FSC_SERVICE_UUID,
          initialMtu: 20,
          characteristics: [
            { uuid: FSC_NOTIFY_UUID, properties: { notify: true } },
            { uuid: FSC_WRITE_UUID, properties: { writeWithoutResponse: true, write: true } },
          ],
        };
      case "CustomFlow1000":
        return {
          address: "A1:1B:00:00:10:00",
          name: "ALLBlue-CUSTOM-1000",
          serviceUuid: CUSTOM_SERVICE_UUID,
          initialMtu: 64,
          characteristics: [
            { uuid: CUSTOM_NOTIFY_UUID, properties: { notify: true } },
            { uuid: CUSTOM_WRITE_UUID, properties: { writeWithoutResponse: true, write: true } },
            { uuid: CUSTOM_FLOW_UUID, properties: { notify: true } },
          ],
        };
    }
  }

  private async deliverNotification(uuid: string, payload: Uint8Array): Promise<void> {
    await this.page.evaluate(
      ({ targetUuid, data }) => {
        const deliver = (
          window as unknown as {
            __ALLBLUE_DELIVER_GATT_NOTIFY__?: (u: string, b: number[]) => boolean;
          }
        ).__ALLBLUE_DELIVER_GATT_NOTIFY__;
        deliver?.(targetUuid, data);
      },
      { targetUuid: uuid, data: Array.from(payload) },
    );
  }

  async pushNotification(uuid: string, payload: Uint8Array): Promise<void> {
    this.opChain = this.opChain
      .then(() => this.deliverNotification(uuid, payload))
      .catch(() => {});
    await this.opChain;
  }

  private async handleCharacteristicOp(event: {
    characteristicId: string;
    type: "read" | "write" | "subscribe-to-notifications" | "unsubscribe-from-notifications";
    data?: string;
  }): Promise<void> {
    const meta = this.charsById.get(event.characteristicId);
    if (!meta) {
      await this.browserCdp
        .send("BluetoothEmulation.simulateCharacteristicOperationResponse", {
          characteristicId: event.characteristicId,
          type: event.type,
          code: 0x0a,
        })
        .catch(() => {});
      return;
    }

    if (event.type === "subscribe-to-notifications") {
      this.cccdOrder.push(meta.uuid);
      if (this.profile === "IvtFf00WithFf03") {
        if (meta.uuid === IVT_FLOW_UUID) {
          if (this.notifyEnabled) this.cccdOrderViolation = true;
          this.flowEnabled = true;
          // Emit instant FF03 [0x02, 0xB6, 0x00] (MTU=182) + [0x01, 0x04] (4 credits) upon 0x2902 enable.
          this.peerCredits = 4;
          await this.deliverNotification(IVT_FLOW_UUID, new Uint8Array([0x02, 0xb6, 0x00]));
          await this.deliverNotification(IVT_FLOW_UUID, new Uint8Array([0x01, 0x04]));
        } else if (meta.uuid === IVT_NOTIFY_UUID) {
          if (!this.flowEnabled) this.cccdOrderViolation = true;
          this.notifyEnabled = true;
        }
      } else if (this.profile === "CustomFlow1000") {
        if (meta.uuid === CUSTOM_FLOW_UUID) {
          if (this.notifyEnabled) this.cccdOrderViolation = true;
          this.flowEnabled = true;
          this.peerCredits = 3;
          // Custom flow frame: [0xAA, credits=3, mtu_be=64 (0x00, 0x40)].
          await this.deliverNotification(
            CUSTOM_FLOW_UUID,
            new Uint8Array([0xaa, 0x03, 0x00, 0x40]),
          );
        } else if (meta.uuid === CUSTOM_NOTIFY_UUID) {
          if (!this.flowEnabled) this.cccdOrderViolation = true;
          this.notifyEnabled = true;
        }
      } else {
        this.notifyEnabled = true;
      }

      await this.browserCdp.send("BluetoothEmulation.simulateCharacteristicOperationResponse", {
        characteristicId: event.characteristicId,
        type: event.type,
        code: 0,
      });
      return;
    }

    if (event.type === "unsubscribe-from-notifications") {
      await this.browserCdp
        .send("BluetoothEmulation.simulateCharacteristicOperationResponse", {
          characteristicId: event.characteristicId,
          type: event.type,
          code: 0,
        })
        .catch(() => {});
      return;
    }

    if (event.type === "write") {
      const bytes = new Uint8Array(Buffer.from(event.data ?? "", "base64"));
      this.writtenChunks.push(bytes);
      for (const b of bytes) this.receivedBytes.push(b);

      if (this.profile === "IvtFf00WithFf03") {
        if (bytes.byteLength > this.currentMtu) this.mtuViolation = true;
        if (this.peerCredits === 0) this.creditViolation = true;
        else this.peerCredits -= 1;

        await this.browserCdp.send("BluetoothEmulation.simulateCharacteristicOperationResponse", {
          characteristicId: event.characteristicId,
          type: event.type,
          code: 0,
        });

        if (this.peerCredits <= 1 && this.flowEnabled) {
          this.peerCredits += 4;
          await this.deliverNotification(IVT_FLOW_UUID, new Uint8Array([0x01, 0x04]));
        }
        if (this.echoEnabled && this.notifyEnabled) {
          await this.deliverNotification(IVT_NOTIFY_UUID, bytes);
        }
        return;
      }

      if (this.profile === "CustomFlow1000") {
        if (bytes.byteLength > this.currentMtu) this.mtuViolation = true;
        if (this.peerCredits === 0) this.creditViolation = true;
        else this.peerCredits -= 1;

        await this.browserCdp.send("BluetoothEmulation.simulateCharacteristicOperationResponse", {
          characteristicId: event.characteristicId,
          type: event.type,
          code: 0,
        });

        if (this.peerCredits <= 1 && this.flowEnabled) {
          this.peerCredits += 3;
          await this.deliverNotification(
            CUSTOM_FLOW_UUID,
            new Uint8Array([0xaa, 0x03, 0x00, 0x40]),
          );
        }
        if (this.echoEnabled && this.notifyEnabled) {
          await this.deliverNotification(CUSTOM_NOTIFY_UUID, bytes);
        }
        return;
      }

      // IvtFf00NoFf03 or FscUart: chunked mode without credit ledger.
      await this.browserCdp.send("BluetoothEmulation.simulateCharacteristicOperationResponse", {
        characteristicId: event.characteristicId,
        type: event.type,
        code: 0,
      });
      const notifyUuid = this.profile === "FscUart" ? FSC_NOTIFY_UUID : IVT_NOTIFY_UUID;
      if (this.echoEnabled && this.notifyEnabled) {
        await this.deliverNotification(notifyUuid, bytes);
      }
    }
  }

  stats(): BleTwinStats {
    return {
      profile: this.profile,
      cccdOrder: [...this.cccdOrder],
      cccdOrderViolation: this.cccdOrderViolation,
      creditViolation: this.creditViolation,
      mtuViolation: this.mtuViolation,
      writtenChunkSizes: this.writtenChunks.map(c => c.byteLength),
      receivedPayload: new Uint8Array(this.receivedBytes),
    };
  }

  async simulateDisconnect(): Promise<void> {
    await this.browserCdp
      .send("BluetoothEmulation.simulateGATTDisconnection", { address: this.deviceAddress })
      .catch(() => {});
  }

  async dispose(): Promise<void> {
    await this.browserCdp.send("BluetoothEmulation.disable").catch(() => {});
    await this.pageCdp.send("DeviceAccess.disable").catch(() => {});
    await this.browserCdp.detach().catch(() => {});
    await this.pageCdp.detach().catch(() => {});
  }
}
