import { expect, test } from "@playwright/test";
import { CdpBleTwinController, installBleNotificationBridge } from "./cdp-ble-twin.js";
import { installW3cWireSimulators } from "./w3c-wire-simulators.js";

for (const transport of ["usb", "serial", "ble"]) {
  test("Dart " + transport + " chooses in a real click and reopens silently", async ({ page }) => {
    await installW3cWireSimulators(page);
    await installBleNotificationBridge(page);
    await page.route("**/dart-access.html", route => route.fulfill({
      contentType: "text/html",
      body: '<button id="add">Add device</button><script defer src="/dart-access.js"></script>',
    }));
    await page.goto("/dart-access.html");
    await page.waitForFunction(() => "dartAccess" in window);
    const twin = transport === "ble" ? await CdpBleTwinController.attach(page, "IvtFf00NoFf03") : undefined;
    try {
      await page.evaluate(t => {
        const button = document.querySelector("button")!;
        const api = (navigator as any)[t === "ble" ? "bluetooth" : t];
        const method = t === "serial" ? "requestPort" : "requestDevice";
        const choose = api[method].bind(api);
        let clicking = false;
        let calls = 0;
        api[method] = (...args: unknown[]) => {
          if (!clicking || !navigator.userActivation.isActive) throw Error("chooser lost user activation");
          calls++;
          return choose(...args);
        };
        button.onclick = async () => {
          try {
            clicking = true;
            const pending = (window as any).dartAccess(t);
            clicking = false;
            button.textContent = await pending + " " + calls;
          } catch (error) {
            button.textContent = String(error);
          }
        };
      }, transport);
      for (const count of [1, 2]) {
        await page.locator("button").click();
        await expect(page.locator("button")).toHaveText("ready " + count, { timeout: 8000 });
      }
    } finally {
      await twin?.dispose();
    }
  });
}

test("Dart WebUSB matches raw serial selectors and opens a discovered endpoint", async ({ page }) => {
  await installW3cWireSimulators(page);
  await page.route("**/dart-access.html", route => route.fulfill({
    contentType: "text/html",
    body: '<script defer src="/dart-access.js"></script>',
  }));
  await page.goto("/dart-access.html");
  await page.waitForFunction(() => "dartUsbSerial" in window);
  const result = await page.evaluate(async () => {
    const usb = (navigator as any).usb;
    const [device] = await usb.getDevices();
    device.serialNumber = "serial\0suffix";
    device.productName = "Printer\0\0";
    usb.getDevices = async () => [device];
    return (window as any).dartUsbSerial();
  });
  expect(result).toBe("ready");
});
