# USB, UART, and Classic loopback fixtures

Record the adapter model and revision, operating system and driver, port path or
ALLBlue device ID, USB VID:PID, line configuration, and how the cut relay and
independent byte counter are attached. Keep a second control path so cutting the
device under test leaves the fixture controller running.

## USB-to-UART bridges

Use TTL UART modules with exposed signal pins. Check the module's actual I/O
voltage and the board's pin labels before wiring. A TTL UART pin must never be
connected to an RS-232 voltage-level port. Disconnect the module while changing
jumpers.

1. With the module unplugged, jumper **TXD to RXD** on a single channel. On a
   two-channel FT2232H, jumper A or B and record which interface was used.
   Leave the power pins open.
2. For a two-device echo fixture, connect TXD to the other device's RXD,
   connect RXD to its TXD, and connect ground to ground. Use matching voltage
   levels. On the fixture device, forward received bytes unchanged with no
   framing or line editing.
3. For RTS/CTS tests, connect DUT RTS to fixture CTS and DUT CTS to fixture
   RTS. On a single module, RTS to CTS can check wiring; use the two-device
   fixture to withdraw CTS, prove writes stall, then reassert CTS and check
   the complete payload. Probe DTR/RTS or wire to matching status inputs where
   present. Keep the fixture separately powered for cut and restore.
4. Start with **115200, 8N1, no software flow control** so XON/XOFF are ordinary
   test bytes. Confirm the OS exposes the port, then run all four stages.
   Schedule the physical USB cut with a per-port switch or relay that drops
   the device from the host, including all signals needed for re-enumeration.
   Removing TX/RX alone leaves most USB serial drivers connected.

| Chipsets | Additional physical probes |
| --- | --- |
| FT232R, FT231X, FT2232H | Sample 9600, 115200, and up to 3000000 baud where the module supports it. Use a USB analyzer to confirm status bytes on every FTDI bulk IN packet at the configured latency timer, including odd lengths and multi-packet bursts. Confirm neither status octet enters an ALLBlue frame. Observe DTR, RTS and CTS transitions. |
| CP2102, CP2104, CP2102N | Capture interface enable, baud, line coding, and flow control requests. Check 8N1, 8E1 and 7O2 on both ends. Use a 7-bit payload for 7O2 and keep the mandatory binary test at eight data bits. Run independent traffic in each direction and check the capture for FIFO loss and RTS/CTS gating. |
| CH340G, CH340C, CH341A | Use a CH341A in UART mode. Measure 115200, 256000 and 921600 baud where supported. Check parity, stop bits, and reported modem status against a UART analyzer. |
| USB CDC-ACM (nRF52840, RP2040, STM32) | Load a USB CDC-ACM device application that echoes every received byte unchanged. Verify the communications interface (class 02, subclass 02) and data interface. Observe `SET_LINE_CODING` and `SET_CONTROL_LINE_STATE` when the host changes settings; capture the settings on the UART if the device bridges one. |

For CDC-ACM use the enumerated COM port on Windows, `/dev/cu.usbmodem*` on
macOS, or `/dev/ttyACM*` on Linux. On Android grant USB host permission for the
actual device; on Chromium grant Web Serial permission in a secure context.
The mobile/browser bench adapter should open the granted device through the
target SDK.

## USB Bulk and Printer

Use a USB device-mode board or USB gadget controller with known VID:PID and
one bulk OUT plus one bulk IN endpoint on the target interface. Configure its
firmware to return the OUT byte stream unchanged on IN and preserve packet
order on short and multi-packet transfers. On a Linux device controller,
FunctionFS can expose the interface to an echo process that reads its bulk OUT
endpoint and writes the same bytes to bulk IN. For Windows printer testing,
use a **bidirectional** printer-class device (class 07, subclass 01,
protocol 02) that echoes bulk data and returns a controlled IEEE-1284 device
ID. Bind the expected driver for each run and verify the ID against the
fixture. For WinUSB expose the intended vendor interface and use the appropriate
WinUSB binding for the test device.

Use a fixture with additional configurations/alternate settings for selection
tests. For duplicate-device tests, program two units with the same VID:PID
and no serial string. Plug them into separate labeled ports and select by
ALLBlue discovery ID. Cut the other unit first to confirm selection, then run
the disconnect stage on the chosen unit. On Linux, test both kernel-driver
detach and keep where the fixture binds a kernel driver. On Android grant
USB Host access, and on Chromium grant WebUSB permission to the target
interface. Use the recorded endpoint addresses, configuration and alternate
setting in the bench configuration.

## Bluetooth Classic

Use an RFCOMM server that publishes the SPP UUID
`00001101-0000-1000-8000-00805f9b34fb` through SDP and echoes received bytes
unchanged. Pair or bond it when the host backend requires pairing. Record the
peer address, UUID, and server channel. For backends supporting direct
channel selection, run once by UUID and once by the configured RFCOMM channel
(1–30). Use the same binary payload on a licensed MFi accessory that presents
an echo protocol under ExternalAccessory. Record the exact protocol string,
grant accessory access, and select it through the app or SDK adapter.

Cut radio power or isolate RF while keeping the host's fixture connection
alive. Restore the same peer identity and wait for it to be discoverable
before re-running open. Record the radio supervision settings alongside the
measured disconnect time.
