import { expect, test } from "@playwright/test";
import { installW3cWireSimulators } from "./w3c-wire-simulators.js";

test("interactive serial discovery retains user activation and reports only its own chooser", async ({ page }) => {
  await installW3cWireSimulators(page);
  await page.goto("/");
  await page.waitForFunction(() => "__ALLBLUE_VHIL__" in window);
  await page.evaluate(() => {
    const { ALLBlue } = (window as any).__ALLBLUE_VHIL__;
    const button = document.querySelector<HTMLButtonElement>("#gesture")!;
    button.onclick = async () => {
      const activity = ALLBlue.watchDiscoveryState("serial").getReader();
      const discovery = ALLBlue.discover({ transport: "serial", interactive: true }).getReader();
      const device = await discovery.read();
      const finished = await discovery.read();
      const values = [];
      for (let i = 0; i < 3; i++) values.push((await activity.read()).value);
      await activity.cancel();
      button.dataset.result = JSON.stringify([device.value.transport, finished.done, values]);
    };
  });
  const button = page.locator("#gesture");
  await button.click();
  await expect(button).toHaveAttribute("data-result", JSON.stringify(["serial",true,[false,true,false]]));
});
