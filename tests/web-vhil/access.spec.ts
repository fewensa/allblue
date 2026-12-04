import { expect, test } from "@playwright/test";
import { installW3cWireSimulators } from "./w3c-wire-simulators.js";

for (const transport of ["usb", "serial", "ble"] as const) {
  test(transport + " starts selection during the initial and warm click", async ({ page }) => {
    await installW3cWireSimulators(page);
    await page.goto("/");
    await page.waitForFunction(() => "__ALLBLUE_VHIL__" in window);
    await page.evaluate(transport => {
      const { ALLBlue, AccessRequest } = (window as any).__ALLBLUE_VHIL__;
      const template = transport === "usb" ? { transport, vid: 0x0fe6, pid: 0x811e } : { transport };
      const apiName = transport === "ble" ? "bluetooth" : transport;
      const method = transport === "serial" ? "requestPort" : "requestDevice";
      const device = Object.assign(new EventTarget(), { id: "ble-click", gatt: { async connect() {} } });
      if (transport === "ble") {
        Object.defineProperty(navigator, "bluetooth", { configurable: true, value: {
          getDevices: async () => [device], requestDevice: async () => device,
        } });
      }
      const api = (navigator as any)[apiName];
      const choose = api[method].bind(api);
      let active = false;
      let calls = 0;
      api[method] = (...args: unknown[]) => {
        if (!active || !navigator.userActivation.isActive) throw Error("chooser lost click activation");
        calls++;
        return choose(...args);
      };
      const button = document.querySelector<HTMLButtonElement>("#gesture")!;
      button.onclick = async () => {
        active = true;
        const pending = ALLBlue.requestAccess(AccessRequest.select(template));
        active = false;
        const access = await pending;
        if (access.status !== "ready") throw Error(access.status);
        const snapshot = await ALLBlue.accessStatus(AccessRequest.open(access.endpoint));
        if (snapshot.status !== "ready") throw Error(snapshot.status);
        if (transport !== "ble") {
          const channel = await ALLBlue.open(access.endpoint, { interactive: false });
          await channel.close();
        }
        button.dataset.calls = String(calls);
      };
    }, transport);
    const button = page.locator("#gesture");
    for (const count of [1, 2]) {
      await button.click();
      await expect(button).toHaveAttribute("data-calls", String(count));
    }
  });
}
