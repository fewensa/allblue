# Nordic BLE reference peer

This Zephyr application exposes one selected profile at a time and echoes
incoming bytes unchanged. The DK console uses the board UART over the debug
USB port at 115200 baud. The nRF52840 Dongle uses a USB CDC-ACM shell.

## Build and flash

Use a Zephyr **v4.1.0** west workspace and an ARM-enabled Zephyr SDK
(**0.17.0**). Use CMake 3.x, Ninja, and the dependencies from the [Zephyr
getting started guide](https://docs.zephyrproject.org/4.1.0/develop/getting_started/index.html).
Run the following inside the Zephyr workspace with the absolute application
path. Use distinct build directories when switching profiles.

```sh
peer=/path/to/allblue/tests/hil-hardware/firmware/nrf52-allblue-peer
west build -b nrf52840dk/nrf52840 -s "$peer" -d build/ivt
west flash -d build/ivt

west build -b nrf52840dk/nrf52840 -s "$peer" -d build/fsc -- -DEXTRA_CONF_FILE=fsc.conf
west build -b nrf52840dk/nrf52840 -s "$peer" -d build/fsc-combined -- -DEXTRA_CONF_FILE=fsc-combined.conf
west build -b nrf52840dk/nrf52840 -s "$peer" -d build/custom -- -DEXTRA_CONF_FILE=custom.conf
```

For the Dongle use `nrf52840dongle/nrf52840`. With the factory bootloader,
place it in DFU mode and package the built `zephyr/zephyr.hex` as a Nordic
application update. Using the legacy nRF5 SDK DFU commands:

```sh
west build -b nrf52840dongle/nrf52840 -s "$peer" -d build/dongle
nrfutil pkg generate --hw-version 52 --sd-req 0x00 \
  --application build/dongle/zephyr/zephyr.hex --application-version 1 peer.zip
nrfutil dfu usb-serial -pkg peer.zip -p /dev/ttyACM0
```

Use the bootloader's current port for DFU. The application console can
enumerate as a different port after reboot. Use an SWD probe for a Dongle
without the factory bootloader.

On the nRF5340 DK, flash the IPC controller to the network core and the peer
to the application core. Build the controller from the same Zephyr revision.

```sh
west build -b nrf5340dk/nrf5340/cpunet -s zephyr/samples/bluetooth/hci_ipc -d build/hci-ipc
west flash -d build/hci-ipc
west build -b nrf5340dk/nrf5340/cpuapp -s "$peer" -d build/peer-5340
west flash -d build/peer-5340
```

After flashing, scan for `ALLBlue HIL Peer` or assign unique
`CONFIG_BT_DEVICE_NAME` values when multiple peers are powered. Use the
device's platform-specific discovery ID or unique name in the matrix runner.

## IvtFf00

- `FF00` service, `FF02` input, `FF01` echoed output, `FF03` flow notifications.
- Subscribe to the `FF03` CCCD (`2902`) before `FF01`. The peer sends
  `02 <maximum payload LE16>` and then `01 08` once subscribed in order.
  Each accepted and echoed input returns one credit. Credit grants can be
  batched as `01 <credit count>`.
- `peer mtu 64` sends a dynamic update capped at 64 bytes or the current
  ATT payload, whichever is smaller. `peer mtu 0` restores the ATT-derived
  cap. Negotiate ATT MTU 23, 247 and 512 on the central where supported
  and check the advertised payload cap of 20, 244 or 509 respectively.
  The peer also publishes changes after successful ATT MTU negotiation.
- `peer starvation 1` withholds initial and replenished credits. Remaining
  credits already held by the client still work. Drive enough writes to
  consume them, then verify credit timeout or configured suffix fallback.
  Use `peer starvation 0` to send withheld credits and restore normal flow.
- `peer stats` shows bytes echoed, bytes written to sink, queue rejections
  and subscription-order errors for the current connection.

## FscUart

The advertised `FFF0` service exposes the following attributes.

| UUID | Behavior |
| --- | --- |
| `FFF1` | Write with or without response, echoed on `FFF2` |
| `FFF2` | Notifications for `FFF1` |
| `FFF3` | Write with response, sink only, counted by `peer stats` |
| `FFF4` | Write with or without response and notify on the same characteristic |

The image also exposes the FSC UUIDs used by ALLBlue's native
`BleProfile::FscUart` resolver: service
`49535343-fe7d-4ae5-8fa9-9fafd205e455`, write
`49535343-8841-43f4-a8d4-ecbe34729bb3`, notify
`49535343-1e4d-4bd9-ba61-23c647249616` and combined
`49535343-aca3-481c-91ec-d85e28a60318`. Use the combined-only overlay to
exercise automatic fallback when the separate pair is unavailable. To
test the short UUID service explicitly, select a custom endpoint with
service `0000fff0-0000-1000-8000-00805f9b34fb` and corresponding
write/notify UUIDs.

## Custom service

The service `ab001360-4821-4ab6-9438-000000000001` is omitted from advertising
by default. Find the peer by name or address and perform GATT discovery
after connecting. On Web Bluetooth include the service in the request's
optional services. Enable `CONFIG_PEER_CUSTOM_ADVERTISE_UUID=y` to compare
service-filtered advertising and discovery.

The same UUID prefix ending in `0002` accepts write with or without
response, and `0003` notifies the echo after subscription. A one-shot read at
`ab001360-4821-4ab6-9438-000000000004` returns
`00 0A 0D 11 13 FF`. A second read on the same connection returns ATT
Read Not Permitted. Reconnecting resets the read. Record discovery, read,
RSSI and address results from the central OS or SDK where each is available.

## Native timing overlay

Use the default IVT profile in a separate build directory.

```sh
west build -b nrf52840dk/nrf52840 -s "$peer" -d build/native-timing -- -DEXTRA_CONF_FILE=native-timing.conf
west flash -d build/native-timing
```

For the Dongle, use the same overlay with the Dongle board target and install
the image using the DFU steps above.

In this dedicated fixture image, the marked
acknowledged FF02 write `ABH-A` delays its response by 1200 ms and echoes its
payload. The acknowledged `ABH-E` write delays 60 ms and returns ATT Write
Not Permitted. FF04 is a counted sink for unacknowledged writes. FF01 stays
subscribed and supports Read. Its first read sends N1, delays 150 ms, then
returns R1. Later reads emit N3, N4, and so on, delay 1100 ms, and return R2,
R3, and so on. The host can echo N0 and N2 around the first read. Reconnect
to reset the read sequence. The console logs receipt and response times.
Use the [native Bluetooth probes](../../native-bluetooth/README.md) to
correlate them with the host and ATT or native callback trace.
