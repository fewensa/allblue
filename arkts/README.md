# ALLBlue for HarmonyOS NEXT

Download `allblue-v<version>-ohos-arkts.har` from GitHub Releases. Add it to your app module's `oh-package.json5` and run `ohpm install`.

```json5
"dependencies": {
  "@allbluex/allblue": "file:./libs/allblue-v0.3.1-ohos-arkts.har"
}
```

The HAR supports HarmonyOS 5.0.0 (API 12) and contains native libraries for arm64-v8a and x86_64. Compile the app with API 19 or newer. Check `ALLBlue.supportsTransport()` at runtime. Serial and HID capabilities depend on the OS and hardware.

Declare the permissions used by your app in its `module.json5`. For Bluetooth, set your app's own resource and UIAbility name in `reason` and `usedScene`. USB attachment rights are per device.

```json5
"requestPermissions": [
  {
    "name": "ohos.permission.ACCESS_BLUETOOTH",
    "reason": "$string:access_bluetooth",
    "usedScene": { "abilities": ["EntryAbility"], "when": "inuse" }
  },
  { "name": "ohos.permission.INTERNET" },
  { "name": "ohos.permission.GET_NETWORK_INFO" },
  { "name": "ohos.permission.GET_WIFI_INFO" }
]
```

Initialize in your UIAbility and clear the ability from the host when it is destroyed.

```typescript
import { AllblueOhosHost } from '@allbluex/allblue';

const host = AllblueOhosHost.initialize(this.context);
host.setUiAbilityContext(this.context);
// In onDestroy:
host.clearUiAbilityContext(this.context);
```

For an explicit, user-initiated permission action, call `ALLBlue.requestAccess(AccessRequest.discover(Transport.Ble))`. Use `ALLBlue.accessStatus()` to check without prompting.

```typescript
import { ALLBlue, ALLBlueHidDevice, BleEndpoint, ClassicEndpoint, UsbEndpoint,
  SerialEndpoint, TcpEndpoint, UdpEndpoint, Endpoint, NetProtocol, Transport } from '@allbluex/allblue';

const ble: BleEndpoint = { transport: Transport.Ble, deviceId: 'device-id' };
const classic: ClassicEndpoint = { transport: Transport.Classic, deviceId: 'device-id' };
const usb: UsbEndpoint = { transport: Transport.Usb, vid: 0x1234, pid: 0x5678 };
const serial: SerialEndpoint = { transport: Transport.Serial, path: '/dev/ttyUSB0', baudRate: 115200 };
const tcp: TcpEndpoint = { transport: Transport.Net, protocol: NetProtocol.Tcp, host: '192.168.1.20', port: 9100 };
const udp: UdpEndpoint = { transport: Transport.Net, protocol: NetProtocol.Udp, remoteHost: '192.168.1.20', remotePort: 9100 };

const examples: Endpoint[] = [ble, classic, usb, serial, tcp, udp];
for (const endpoint of examples) {
  if (!ALLBlue.supportsTransport(endpoint.transport)) continue;
  const channel = await ALLBlue.open(endpoint, { interactive: true });
  try {
    await channel.write(new Uint8Array([0x41]));
  } finally {
    await channel.close();
  }
}

const devices = await ALLBlueHidDevice.devices();
if (devices.length !== 0) {
  const hid = await ALLBlueHidDevice.open(devices[0], { interactive: true });
  try {
    await hid.writeOutputReport(0, new Uint8Array([0x41]));
  } finally {
    await hid.close();
  }
}
```

`discover()`, `watch()`, `watchPackets()`, state streams, and HID report streams expose `listen()` for callbacks and `getReader()` for Promise-based reads. Cancel the subscription or reader to release the native watcher. Each channel watcher receives incoming events independently.

Run the portable contract tests with `arkts/tests/run.sh` and `python3 scripts/check-sdk-surface.py`. To assemble a release HAR, configure DevEco Studio's Hvigor and OHPM executables and run:

```sh
python3 arkts/build-har.py --native-dir /path/to/ohos-libraries --output-dir /path/to/dist
```

The input directory must contain `arm64-v8a/` and `x86_64/`, each with `liballblue.so`, `liballblue_hid.so`, and `liballblue_ohos_napi.so`. The build verifies the packaged libraries against those inputs. The host can inspect the current Wi-Fi association. Hotspot scanning and association require privileged HarmonyOS APIs and return `UnsupportedError`.
