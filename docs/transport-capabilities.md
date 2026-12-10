# Transport capabilities

Use the synchronous query to decide which connection choices to show. It reports
the intersection of compiled-in transports and those supported by the host.
Hardware presence, radio state, permission, and device selection are checked
by the normal access and discovery APIs.

The default native build includes all transport features. Use
`--no-default-features --features bluetooth` for BLE and Classic,
`--no-default-features --features wireless` for Bluetooth and network, or
`--no-default-features --features mobile` for Bluetooth, network, and USB.
The same groups are available on the `allblue` and `allblue-ffi` crates.
iOS supports BLE, Classic, and network. Android's transport mask excludes
desktop serial discovery. When the serial backend is included, explicit Android
tty paths, USB serial host IDs, and supplied descriptors can still be opened.
HarmonyOS / OpenHarmony (API 12+) probes host capabilities at runtime via the
registered OHOS Host VTable: BLE, Classic SPP, USB Host, Serial (USB-Serial
chips on API 12+ and native `serialManager` on API 19+), Net (including
`OH_NetConn_BindSocket`), and HID (control transfer fallback on API 12+ and
interrupt transfers on API 16+). Public Wi-Fi hotspot join and SSID scan APIs
are not exposed on HarmonyOS and return `Unsupported`.

An aggregate selector is supported when the capability set is nonempty.
`devices(all)` and `discover(all)` skip missing transports. Supply network
discovery options to probe a network or browse DNS-SD services.

An explicit unavailable transport uses the existing Unsupported error code
or access status. Read the accompanying message to distinguish a build that
omits the transport from an operating system that cannot support it.

Dynamic SDK loaders return an empty capability set when an older native library
lacks the query. Existing operations keep using the loaded library's behavior.
Node can query an already loaded library, a local override, or a verified cache.
On a fresh install, await `loadNative()` to acquire the library before querying.
