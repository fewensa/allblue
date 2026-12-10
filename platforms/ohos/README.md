# ALLBlue HarmonyOS platform host

This source module is shared by the ArkTS SDK and Flutter OHOS plugin. The consuming app's product uses `compatibleSdkVersion: "5.0.0(12)"` and an SDK with API 19 or newer. The host checks runtime USB interrupt support and loads native serial support only on systems that advertise it. Rust's USB-serial drivers use the USB bridge on API 12 and newer.

Install the host once on the ArkTS runtime with `AllblueOhosHost.install(context)`. Forward the current UI ability with `setUiAbilityContext(context)` when permission requests can be presented and call `clearUiAbilityContext(context)` when that ability detaches.

The app declares `ohos.permission.ACCESS_BLUETOOTH` for BLE and Classic, `ohos.permission.INTERNET` and `ohos.permission.GET_NETWORK_INFO` for native network operations, and `ohos.permission.GET_WIFI_INFO` for the current Wi-Fi association. Add the Bluetooth usage reason in the app manifest. USB and native serial use the kit's per-device authorization. BSSID requires `GET_WIFI_PEERS_MAC` and may be absent. Hotspot control returns `Unsupported` because those HarmonyOS operations require privileged Wi-Fi APIs.

For each ABI, package `liballblue.so`, `liballblue_hid.so`, and `liballblue_ohos_napi.so` together under `libs/<abi>/`. The latter two libraries expose separate HID and N-API surfaces. The N-API library links to the SDK's `libace_napi.z.so`. The native declaration is in `src/main/cpp/types/liballblue_ohos_napi/index.d.ts`.

Run the kit mocks from the repository root with Node 24 or newer.

```sh
node --import ./platforms/ohos/test/register-mocks.mjs --test ./platforms/ohos/test/bridges.test.mjs
```
