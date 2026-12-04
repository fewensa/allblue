import asyncio
import os
import sys
import threading

import allblue
import pytest

from allblue import ALLBlueCancelledError, UnsupportedError, classic
from allblue._cdefs import ffi


@pytest.mark.skipif(bool(os.getenv("ALLBLUE_MFI_FIXTURE")), reason="fixture models an ExternalAccessory host")
def test_accessory_host_capability():
    if sys.platform != "ios":
        with pytest.raises(UnsupportedError):
            classic.show_accessory_picker()
        with pytest.raises(UnsupportedError):
            asyncio.run(classic.show_accessory_picker_async())
    if sys.platform not in ("darwin", "ios"):
        with pytest.raises(UnsupportedError):
            classic.watch_accessories()


class AccessoryFixture:
    def __init__(self):
        self.events = iter((True, False))
        self.blocked = threading.Event()
        self.stopped = threading.Event()
        self.freed = threading.Event()
        self.reading = False
        self.releases = 0

    def allblue_classic_watch_accessories(self, out):
        out[0] = ffi.cast("struct allblue_accessory_watcher *", 1)
        return 0

    def allblue_classic_accessory_next(self, handle, wait, attached, device):
        assert handle and wait == 1
        event = next(self.events, None)
        if event is None:
            self.reading = True
            self.blocked.set()
            assert self.stopped.wait(2)
            self.reading = False
            return 0
        self.raw = ffi.new("allblue_device_t *")
        self.device_id = ffi.new("char[]", b"accessory:42")
        self.raw.id = self.device_id
        self.raw.transport = 2
        device[0] = self.raw
        attached[0] = event
        return 0

    def allblue_devices_free(self, raw, count):
        assert raw == self.raw and count == 1
        self.raw = self.device_id = None
        self.releases += 1

    def allblue_classic_accessory_stop(self, handle):
        assert handle
        self.stopped.set()

    def allblue_classic_accessory_free(self, handle):
        assert handle and self.stopped.is_set() and not self.reading
        self.freed.set()


def test_accessory_event_ownership_and_cancellation(monkeypatch):
    fixture = AccessoryFixture()
    monkeypatch.setattr(classic, "native", lambda: fixture)

    async def consume():
        async with classic.watch_accessories() as watcher:
            attached = await watcher.__anext__()
            removed = await watcher.__anext__()
            assert attached.attached and not removed.attached
            assert attached.device.id == removed.device.id == "accessory:42"
            assert fixture.releases == 2

            pending = asyncio.create_task(watcher.__anext__())
            assert await asyncio.to_thread(fixture.blocked.wait, 2)
            pending.cancel()
            with pytest.raises(ALLBlueCancelledError):
                await pending
            assert await asyncio.to_thread(fixture.freed.wait, 2)
            assert fixture.stopped.is_set()

    asyncio.run(consume())


@pytest.mark.skipif(not os.getenv("ALLBLUE_MFI_FIXTURE"), reason="requires MFi ABI fixture in a fresh process")
def test_accessory_fixture():
    with pytest.raises(ALLBlueCancelledError):
        classic.show_accessory_picker()

    async def consume():
        async with classic.watch_accessories() as watcher:
            await classic.show_accessory_picker_async()
            attached = await watcher.__anext__()
            detached = await watcher.__anext__()
            assert attached.attached and not detached.attached
            assert attached.device.id == detached.device.id == "73"
            assert attached.device.detail.service_uuids == ("com.example.meter",)
            selected, = (device for device in allblue.devices(allblue.Transport.CLASSIC) if device.id == "73")
            endpoint = allblue.ClassicEndpoint(device_id=selected.id, mfi_protocol="com.example.meter")
            async with await allblue.open_async(endpoint, interactive=False) as channel:
                await channel.write(b"A")
                assert await channel.read_exact(1) == b"A"
        with classic.watch_accessories():
            pass

    asyncio.run(consume())
