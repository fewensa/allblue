import os
import allblue
from allblue_hid import ALLBlueHidDevice


def bus(kind):
    env = os.environ
    if kind == "hid":
        vid, pid = int(env["VHIL_HID_VID"]), int(env["VHIL_HID_PID"])
        info, = ALLBlueHidDevice.devices(lambda d: (d.vid, d.pid) == (vid, pid))
        with ALLBlueHidDevice.open(info) as dev:
            data = bytes([0x53]) * 64
            assert dev.write_output_report(0, data) == len(data)
            assert dev.read_input_report(64, 5) == (0, data)
        return
    if kind == "ble":
        ep = allblue.BleEndpoint(env["VHIL_BLE_ADDR"])
    elif kind == "spp":
        ep = allblue.ClassicEndpoint(
            env["VHIL_SPP_ADDR"], secure=False,
            rfcomm_channel=int(env["VHIL_RFCOMM_CHANNEL"]) if "VHIL_RFCOMM_CHANNEL" in env else None,
        )
    else:
        ep = allblue.UsbEndpoint(int(env["VHIL_USB_VID"]), int(env["VHIL_USB_PID"]))
    with allblue.open(ep) as ch:
        data = bytes([0, 83, 255])
        ch.write(data, allblue.WriteMode.IVT_FF03 if kind == "ble" else allblue.WriteMode.DEFAULT)
        assert ch.read_exact(3, timeout=5) == data


if os.environ["VHIL_CASE"] != "serial":
    bus(os.environ["VHIL_CASE"])
    raise SystemExit(0)


def reject(device):
    assert isinstance(device.to_endpoint(), allblue.SerialEndpoint)
    return False


assert not allblue.devices(allblue.Transport.SERIAL, filter=reject)
with allblue.discover(allblue.Transport.SERIAL, filter=reject):
    assert not ALLBlueHidDevice.devices(filter=lambda _: False)

payload = bytes(range(256))
with allblue.open(allblue.SerialEndpoint(os.environ["VHIL_PTY_PATH"])) as channel:
    assert channel.state == allblue.ConnectionState.CONNECTED and channel.max_packet_size > 0
    with channel.watch() as watch, channel.watch_state():
        channel.write(b"\xa5")
        assert next(watch) == b"\xa5"
        channel.clear_read_buffer()
        assert channel.try_read() == b""
        assert allblue.WriteMode.CUSTOM_FLOW == 1000
        channel.set_custom_flow(allblue.CustomFlowConfig(
            lambda _: allblue.FlowDecision(), initial_credits=256, initial_mtu=64))
        channel.write(payload, allblue.WriteMode.CUSTOM_FLOW)
        assert channel.read(1, timeout=5) + channel.read_exact(255, timeout=5) == payload
        copy = bytearray()
        while len(copy) < len(payload):
            copy.extend(next(watch))
        assert copy == payload
