import { expect, test, type Page } from "@playwright/test";
import {
  CUSTOM_FLOW_UUID,
  CUSTOM_NOTIFY_UUID,
  CUSTOM_SERVICE_UUID,
  CUSTOM_WRITE_UUID,
  CdpBleTwinController,
  IVT_FLOW_UUID,
  IVT_NOTIFY_UUID,
  installBleNotificationBridge,
} from "./cdp-ble-twin.js";
import { installW3cWireSimulators } from "./w3c-wire-simulators.js";

async function loadHarnessPage(page: Page): Promise<void> {
  await page.goto("/");
  await page.waitForFunction(
    () => (window as unknown as { __ALLBLUE_READY__?: boolean }).__ALLBLUE_READY__ === true,
  );
  // Click a button to guarantee user-gesture activation for Web Bluetooth requestDevice().
  await page.click("#gesture");
}

test.describe("ALLBlue Layer 3 Browser Web vHIL (Chromium CDP + W3C + Real WASM)", () => {
  test("BLE IvtFf00WithFf03: FF03 CCCD-before-FF01, instant MTU=182 + credits, Broadcast-Tee", async ({
    page,
  }) => {
    await installBleNotificationBridge(page);
    await loadHarnessPage(page);
    const twin = await CdpBleTwinController.attach(page, "IvtFf00WithFf03");

    try {
      const result = await page.evaluate(async () => {
        const { ALLBlue } = (window as unknown as { __ALLBLUE_VHIL__: any }).__ALLBLUE_VHIL__;
        const ch = await ALLBlue.open({ transport: "ble", profile: "ivt-ff00" }, { interactive: true });

        const watched: number[] = [];
        const ac = new AbortController();
        const reader = ch.watch({ signal: ac.signal }).getReader();
        const pump = (async () => {
          try {
            for (;;) {
              const { value, done } = await reader.read();
              if (done) break;
              for (const b of value) watched.push(b);
            }
          } catch {
            // Expected abort.
          }
        })();

        // Write 600 bytes (> 3x 182B MTU) exercising FF03 slicing & credit replenishment.
        const firstPayload = new Uint8Array(600);
        for (let i = 0; i < firstPayload.length; i++) firstPayload[i] = i & 0xff;
        await ch.write(firstPayload);
        const echoedFirst = await ch.readExact(600, { timeoutMs: 5000 });

        // Verify Broadcast-Tee: stale bytes cleared from Track B still arrive in Track A watch().
        const stale = new Uint8Array([0xfe, 0xed, 0xfa, 0xce]);
        await ch.write(stale);
        await new Promise(r => setTimeout(r, 80));
        await ch.clearReadBuffer();

        const fresh = new Uint8Array([0x11, 0x22, 0x33, 0x44, 0x55, 0x66]);
        await ch.write(fresh);
        const exactFresh = await ch.readExact(6, { timeoutMs: 3000 });

        ac.abort();
        await pump;
        const mtu = ch.maxPacketSize;
        await ch.close();

        return {
          mtu,
          echoedFirstLen: echoedFirst.length,
          echoedFirstMatches: echoedFirst.every((b: number, i: number) => b === (i & 0xff)),
          exactFresh: Array.from(exactFresh),
          watchedTail: watched.slice(-10),
          watchedLen: watched.length,
        };
      });

      const stats = twin.stats();
      expect(stats.cccdOrder).toEqual([IVT_FLOW_UUID, IVT_NOTIFY_UUID]);
      expect(stats.cccdOrderViolation).toBe(false);
      expect(stats.creditViolation).toBe(false);
      expect(stats.mtuViolation).toBe(false);
      expect(Math.max(...stats.writtenChunkSizes)).toBe(182);
      expect(result.mtu).toBe(182);
      expect(result.echoedFirstLen).toBe(600);
      expect(result.echoedFirstMatches).toBe(true);
      expect(result.exactFresh).toEqual([0x11, 0x22, 0x33, 0x44, 0x55, 0x66]);
      expect(result.watchedLen).toBe(610);
      expect(result.watchedTail).toEqual([0xfe, 0xed, 0xfa, 0xce, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66]);
    } finally {
      await twin.dispose();
    }
  });

  test("BLE IvtFf00NoFf03: auto-fallback to chunked mode without FF03", async ({ page }) => {
    await installBleNotificationBridge(page);
    await loadHarnessPage(page);
    const twin = await CdpBleTwinController.attach(page, "IvtFf00NoFf03");

    try {
      const result = await page.evaluate(async () => {
        const { ALLBlue } = (window as unknown as { __ALLBLUE_VHIL__: any }).__ALLBLUE_VHIL__;
        const ch = await ALLBlue.open({ transport: "ble", profile: "ivt-ff00" }, { interactive: true });
        const payload = new Uint8Array(55);
        for (let i = 0; i < payload.length; i++) payload[i] = (i * 3) & 0xff;
        await ch.write(payload);
        const echoed = await ch.readExact(55, { timeoutMs: 3000 });
        await ch.close();
        return {
          matches: echoed.every((b: number, i: number) => b === ((i * 3) & 0xff)),
        };
      });

      const stats = twin.stats();
      expect(result.matches).toBe(true);
      expect(stats.writtenChunkSizes).toEqual([20, 20, 15]);
    } finally {
      await twin.dispose();
    }
  });

  test("BLE FscUart: split TX/RX profile discovery and chunked roundtrip", async ({ page }) => {
    await installBleNotificationBridge(page);
    await loadHarnessPage(page);
    const twin = await CdpBleTwinController.attach(page, "FscUart");

    try {
      const result = await page.evaluate(async () => {
        const { ALLBlue } = (window as unknown as { __ALLBLUE_VHIL__: any }).__ALLBLUE_VHIL__;
        const ch = await ALLBlue.open({ transport: "ble", profile: "fsc-uart" }, { interactive: true });
        const msg = new TextEncoder().encode("ALLBLUE-FSC-UART-ECHO-PAYLOAD-0123456789");
        await ch.write(msg);
        const echoed = await ch.readExact(msg.length, { timeoutMs: 3000 });
        await ch.close();
        return new TextDecoder().decode(echoed);
      });

      const stats = twin.stats();
      expect(result).toBe("ALLBLUE-FSC-UART-ECHO-PAYLOAD-0123456789");
      expect(stats.writtenChunkSizes).toEqual([20, 20]);
    } finally {
      await twin.dispose();
    }
  });

  test("BLE CustomFlow1000: custom UUIDs, flow CCCD ordering, [0xAA, credits, mtu_be] framing", async ({
    page,
  }) => {
    await installBleNotificationBridge(page);
    await loadHarnessPage(page);
    const twin = await CdpBleTwinController.attach(page, "CustomFlow1000");

    try {
      const result = await page.evaluate(
        async ({ serviceUuid, writeUuid, notifyUuid, flowUuid }) => {
          const { ALLBlue } = (window as unknown as { __ALLBLUE_VHIL__: any }).__ALLBLUE_VHIL__;
          const ch = await ALLBlue.open({
            transport: "ble",
            profile: "custom",
            serviceUuid,
            writeUuid,
            notifyUuid,
            flowUuid,
            writeMode: "custom-flow",
            customFlow: {
              initialCredits: 0,
              initialMtu: 64,
              parsePacket(packet: Uint8Array) {
                if (packet.length >= 4 && packet[0] === 0xaa) {
                  return { creditDelta: packet[1], newMtu: (packet[2] << 8) | packet[3] };
                }
                return {};
              },
            },
          }, { interactive: true });

          const payload = new Uint8Array(210);
          for (let i = 0; i < payload.length; i++) payload[i] = (i ^ 0x5a) & 0xff;
          await ch.write(payload);
          const echoed = await ch.readExact(210, { timeoutMs: 4000 });
          const mtu = ch.maxPacketSize;
          await ch.close();
          return {
            mtu,
            matches: echoed.every((b: number, i: number) => b === ((i ^ 0x5a) & 0xff)),
          };
        },
        {
          serviceUuid: CUSTOM_SERVICE_UUID,
          writeUuid: CUSTOM_WRITE_UUID,
          notifyUuid: CUSTOM_NOTIFY_UUID,
          flowUuid: CUSTOM_FLOW_UUID,
        },
      );

      const stats = twin.stats();
      expect(stats.cccdOrder).toEqual([CUSTOM_FLOW_UUID, CUSTOM_NOTIFY_UUID]);
      expect(stats.cccdOrderViolation).toBe(false);
      expect(stats.creditViolation).toBe(false);
      expect(stats.mtuViolation).toBe(false);
      expect(stats.writtenChunkSizes).toEqual([64, 64, 64, 18]);
      expect(result.mtu).toBe(64);
      expect(result.matches).toBe(true);
    } finally {
      await twin.dispose();
    }
  });

  test("WebUSB: 0x07 Printer & 0xFF Vendor bulk roundtrip and Broadcast-Tee", async ({ page }) => {
    await installW3cWireSimulators(page);
    await loadHarnessPage(page);

    const result = await page.evaluate(async () => {
      const { ALLBlue } = (window as unknown as { __ALLBLUE_VHIL__: any }).__ALLBLUE_VHIL__;
      const usbDevs = await ALLBlue.devices({ transport: "usb" });

      // 1. 0x07 Printer class device
      const printer = await ALLBlue.open({ transport: "usb", vid: 0x0fe6, pid: 0x811e });
      const cmd = new Uint8Array([0x1b, 0x40, 0x10, 0x04, 0x01]);
      await printer.write(cmd);
      const prnResp = await printer.readExact(cmd.length, { timeoutMs: 2000 });
      await printer.close();

      // 2. 0xFF Vendor class device + Broadcast-Tee
      const vendor = await ALLBlue.open({
        transport: "usb",
        vid: 0x1209,
        pid: 0xa11b,
        interfaceNumber: 1,
      });
      const watched: number[] = [];
      const ac = new AbortController();
      const reader = vendor.watch({ signal: ac.signal }).getReader();
      const pump = (async () => {
        try {
          for (;;) {
            const { value, done } = await reader.read();
            if (done) break;
            for (const b of value) watched.push(b);
          }
        } catch {
          // Expected abort.
        }
      })();

      await vendor.write(new Uint8Array([0xde, 0xad]));
      await new Promise(r => setTimeout(r, 40));
      await vendor.clearReadBuffer();
      await vendor.write(new Uint8Array([0xbe, 0xef, 0x42]));
      const exactVendor = await vendor.readExact(3, { timeoutMs: 2000 });
      ac.abort();
      await pump;
      await vendor.close();

      return {
        deviceCount: usbDevs.length,
        prnResp: Array.from(prnResp),
        exactVendor: Array.from(exactVendor),
        watched,
      };
    });

    expect(result.deviceCount).toBe(2);
    expect(result.prnResp).toEqual([0x1b, 0x40, 0x10, 0x04, 0x01]);
    expect(result.exactVendor).toEqual([0xbe, 0xef, 0x42]);
    expect(result.watched).toEqual([0xde, 0xad, 0xbe, 0xef, 0x42]);
  });

  test("Web Serial: full 0x00..=0xFF binary transparency and Broadcast-Tee", async ({ page }) => {
    await installW3cWireSimulators(page);
    await loadHarnessPage(page);

    const result = await page.evaluate(async () => {
      const { ALLBlue } = (window as unknown as { __ALLBLUE_VHIL__: any }).__ALLBLUE_VHIL__;
      const ports = await ALLBlue.devices({ transport: "serial" });
      const ch = await ALLBlue.open({
        transport: "serial",
        vid: 0x0403,
        pid: 0x6001,
        baudRate: 115200,
      });

      const allBytes = new Uint8Array(256);
      for (let i = 0; i < 256; i++) allBytes[i] = i;

      const watched: number[] = [];
      const ac = new AbortController();
      const reader = ch.watch({ signal: ac.signal }).getReader();
      const pump = (async () => {
        try {
          for (;;) {
            const { value, done } = await reader.read();
            if (done) break;
            for (const b of value) watched.push(b);
          }
        } catch {
          // Expected abort.
        }
      })();

      await ch.write(allBytes);
      const echoed = await ch.readExact(256, { timeoutMs: 3000 });
      ac.abort();
      await pump;
      await ch.close();

      return {
        portCount: ports.length,
        echoedExact: echoed.every((b: number, i: number) => b === i),
        watchedExact: watched.length === 256 && watched.every((b, i) => b === i),
      };
    });

    expect(result.portCount).toBe(1);
    expect(result.echoedExact).toBe(true);
    expect(result.watchedExact).toBe(true);
  });

  test("WebHID: Report ID 0x00 unnumbered and 0x01/0x02/0x05 numbered reports + watchInputReports", async ({
    page,
  }) => {
    await installW3cWireSimulators(page);
    await loadHarnessPage(page);

    const result = await page.evaluate(async () => {
      const { ALLBlueHidDevice } = (window as unknown as { __ALLBLUE_VHIL__: any }).__ALLBLUE_VHIL__;
      const list = await ALLBlueHidDevice.devices(
        (info: { vid: number; usagePage: number }) => info.vid === 0x1209 && info.usagePage === 0xff00,
      );

      // 1. Unnumbered Report ID 0x00 twin (pid 0x1400)
      const unnumberedInfo = list.find((d: { pid: number }) => d.pid === 0x1400);
      const hid0 = await ALLBlueHidDevice.open(unnumberedInfo);
      await hid0.sendFeatureReport(0x00, new Uint8Array([0x10, 0x20, 0x30]));
      const feat0 = await hid0.getFeatureReport(0x00, 32);
      await hid0.writeOutputReport(0x00, new Uint8Array([0x01, 0x02, 0x03, 0x04]));
      const in0 = await hid0.readInputReport(64, { timeoutMs: 2000 });
      await hid0.close();

      // 2. Numbered Report ID 0x01/0x02/0x05 twin (pid 0x1401) + Broadcast-Tee
      const numberedInfo = list.find((d: { pid: number }) => d.pid === 0x1401);
      const hid1 = await ALLBlueHidDevice.open(numberedInfo);
      await hid1.sendFeatureReport(0x05, new Uint8Array([0xaa, 0xbb, 0xcc]));
      const feat5 = await hid1.getFeatureReport(0x05, 64);

      const watched: Array<{ reportId: number; data: number[] }> = [];
      const ac = new AbortController();
      const reader = hid1.watchInputReports({ signal: ac.signal }).getReader();
      const pump = (async () => {
        try {
          for (;;) {
            const { value, done } = await reader.read();
            if (done) break;
            watched.push({ reportId: value.reportId, data: Array.from(value.data) });
          }
        } catch {
          // Expected abort.
        }
      })();

      await hid1.writeOutputReport(0x02, new Uint8Array([0x99, 0x88]));
      await new Promise(r => setTimeout(r, 40));
      await hid1.clearReadBuffer();
      await hid1.writeOutputReport(0x02, new Uint8Array([0x44, 0x55, 0x66]));
      const in1 = await hid1.readInputReport(64, { timeoutMs: 2000 });

      ac.abort();
      await pump;
      await hid1.close();

      return {
        deviceCount: list.length,
        feat0: Array.from(feat0),
        in0: { reportId: in0.reportId, data: Array.from(in0.data) },
        feat5: Array.from(feat5),
        in1: { reportId: in1.reportId, data: Array.from(in1.data) },
        watched,
      };
    });

    expect(result.deviceCount).toBe(2);
    expect(result.feat0).toEqual([0x10, 0x20, 0x30]);
    expect(result.in0).toEqual({ reportId: 0x00, data: [0x01, 0x02, 0x03, 0x04] });
    expect(result.feat5).toEqual([0xaa, 0xbb, 0xcc]);
    expect(result.in1).toEqual({ reportId: 0x01, data: [0x44, 0x55, 0x66] });
    expect(result.watched).toEqual([
      { reportId: 0x01, data: [0x99, 0x88] },
      { reportId: 0x01, data: [0x44, 0x55, 0x66] },
    ]);
  });
});
