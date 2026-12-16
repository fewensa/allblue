"""Private BlueZ D-Bus provider for the .NET, Zig and JVM public SDK tests."""
import argparse
import asyncio
import os
import time

from dbus_next import Message, MessageType, Variant
from dbus_next.aio import MessageBus

ADAPTER = "/org/bluez/hci0"
DEVICE = ADAPTER + "/dev_AA_BB_CC_DD_EE_FF"
IVT = ADAPTER + "/dev_AA_BB_CC_DD_EE_01"
CHAR = "org.bluez.GattCharacteristic1"
DEVICE_IFACE = "org.bluez.Device1"


class Peer:
    def __init__(self, bus):
        self.bus = bus
        self.objects = {ADAPTER: {"org.bluez.Adapter1": {"Powered": Variant("b", True)}}}
        self.frames = []
        self.targeted = []
        self.reads = 0
        self.paths = {}
        for device, service_id, chars in [
            (DEVICE, "fff0", {"fff1": ["write"], "fff2": ["notify"], "fff3": ["read"],
                              "fff4": ["read"], "fff5": ["read"], "fff6": ["write", "write-without-response"]}),
            (DEVICE, "180f", {"fff3": ["read"]}),
            (IVT, "ff00", {"ff01": ["notify"], "ff02": ["write-without-response"], "ff03": ["notify"], "ff04": ["read"], "ff05": ["read"]}),
        ]:
            self.objects[device] = {DEVICE_IFACE: {
                "Address": Variant("s", device.split("dev_")[1].replace("_", ":")),
                "Connected": Variant("b", True), "ServicesResolved": Variant("b", True),
                "Name": Variant("s", "Tag 17"), "Alias": Variant("s", "Stored sensor"),
                "TxPower": Variant("n", -9), "ServiceData": Variant("a{sv}", {"180f": Variant("ay", bytes([0, 100]))}),
                "ManufacturerData": Variant("a{qv}", {76: Variant("ay", bytes([2, 21, 0, 255])),
                                                      4660: Variant("ay", bytes([0, 128]))})}}
            service = device + "/service" + service_id
            self.objects[service] = {"org.bluez.GattService1": {"UUID": Variant("s", service_id)}}
            for uuid, flags in chars.items():
                path = service + "/char" + uuid
                self.objects[path] = {CHAR: {"UUID": Variant("s", uuid), "Flags": Variant("as", flags)}}
                self.paths[uuid] = path

    def notify(self, uuid, payload):
        self.bus.send(Message.new_signal(self.paths[uuid], "org.freedesktop.DBus.Properties",
            "PropertiesChanged", "sa{sv}as", [CHAR, {"Value": Variant("ay", bytes(payload))}, []]))

    def handle(self, msg):
        if msg.message_type != MessageType.METHOD_CALL:
            return
        if msg.member == "GetManagedObjects":
            return Message.new_method_return(msg, "a{oa{sa{sv}}}", [self.objects])
        if msg.member in ("StartNotify", "StopNotify", "Connect", "Disconnect"):
            return Message.new_method_return(msg)
        if msg.member in ("AcquireNotify", "AcquireWrite"):
            return Message.new_error(msg, "org.bluez.Error.NotSupported", "D-Bus characteristic only")
        if msg.member == "ReadValue":
            uuid = msg.path[-4:]
            if uuid in ("fff4", "fff5"):
                powered = Variant("b", uuid == "fff5")
                self.objects[ADAPTER]["org.bluez.Adapter1"]["Powered"] = powered
                self.bus.send(Message.new_signal(ADAPTER, "org.freedesktop.DBus.Properties",
                    "PropertiesChanged", "sa{sv}as", ["org.bluez.Adapter1", {"Powered": powered}, []]))
            if uuid in ("ff04", "ff05"):
                # Publish a peer limit and grant credits after the caller has seen a zero-credit timeout.
                self.notify("ff03", [2, 11, 0])
                self.notify("ff03", [1, 8 if uuid == "ff04" else 1])
            if uuid == "fff3":
                self.reads += 1
            return Message.new_method_return(msg, "ay", [bytes(range(256)) * 2])
        if msg.member == "WriteValue":
            uuid, data = msg.path[-4:], bytes(msg.body[0])
            if uuid == "fff6":
                if not self.targeted:
                    self.notify("fff2", [0xA7])
                self.targeted.append((msg.body[1]["type"].value, data))
            self.frames.append((uuid, data, time.monotonic()))
            return Message.new_method_return(msg)


async def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--paced-ivt-only", action="store_true", help="require no fff6 writes")
    parser.add_argument("consumer", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if not args.consumer:
        parser.error("a consumer command is required")
    bus = await MessageBus().connect()
    await bus.request_name("org.bluez")
    peer = Peer(bus)
    bus.add_message_handler(peer.handle)
    env = dict(os.environ, DBUS_SYSTEM_BUS_ADDRESS=os.environ["DBUS_SESSION_BUS_ADDRESS"])
    proc = await asyncio.create_subprocess_exec(*args.consumer, env=env)
    try:
        code = await asyncio.wait_for(proc.wait(), 30)
    finally:
        if proc.returncode is None:
            proc.kill()
            await proc.wait()
        bus.disconnect()
    if code:
        raise SystemExit(code)
    assert peer.reads == 1, f"Long value read {peer.reads} times"
    paced = [(data, stamp) for uuid, data, stamp in peer.frames if uuid == "fff1"]
    assert b"".join(data for data, _ in paced) == bytes(range(42)), paced
    assert len(paced) >= 3 and all(b[1] - a[1] >= 0.006 for a, b in zip(paced, paced[1:])), paced
    ivt = [data for uuid, data, _ in peer.frames if uuid == "ff02"]
    assert [len(frame) for frame in ivt[:3]] == [11, 11, 3], ivt
    assert b"".join(ivt[:3]) == bytes(range(25)), ivt
    assert len(ivt[3]) == 11 and b"".join(ivt[3:]) == bytes(range(128, 153)), ivt
    if args.paced_ivt_only:
        assert not peer.targeted, peer.targeted
        print("Private BlueZ provider verified long read, paced chunks and IVT delivery")
        return
    prefix = peer.targeted[:-2]
    assert prefix and all(mode == "command" and data and set(data) == {0x5A} for mode, data in prefix), prefix
    received = sum(len(data) for _, data in prefix)
    assert received < 4096
    receipt = b"\xa1" + received.to_bytes(2, "little")
    assert peer.targeted[-2:] == [("request", receipt), ("command", b"\xc1")], peer.targeted
    print("Private BlueZ provider verified long read, paced chunks, targeted request/command cutoff and IVT delivery")


if __name__ == "__main__":
    asyncio.run(main())
