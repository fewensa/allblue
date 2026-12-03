import asyncio
import gc
import os
import select
import sys
import threading
from concurrent.futures import ThreadPoolExecutor

import pytest

import allblue
from allblue._loader import native
from allblue._cdefs import ffi


def test_sync_broadcast_and_buffers(loopback):
    ch, _, packets = loopback
    assert ch.state == allblue.ConnectionState.CONNECTED
    assert ch.max_packet_size == 182
    with ch.watch() as watcher:
        gc.collect()
        ch.write(b"old")
        ch.clear_read_buffer()
        assert ch.try_read() == b""
        ch.write(memoryview(bytearray(b"_data!"))[1:-1])
        assert ch.read_exact(4) == b"data"
        assert [next(watcher), next(watcher)] == [b"old", b"data"]
        ch.write(bytearray(b"x" * 200), allblue.WriteMode.CHUNKED)
        assert packets[-2:] == [b"x" * 182, b"x" * 18]
        assert ch.read(64) == b"x" * 64
        assert ch.try_read() == b"x" * 136
        with pytest.raises(allblue.PacketTooBigError):
            ch.write(b"x" * 183, allblue.WriteMode.SINGLE_PACKET)
    assert list(watcher) == []


def test_watch_packets(loopback):
    ch, _, _ = loopback
    frames = [bytes([1, 2]), bytes([3, 4, 5])]
    with ThreadPoolExecutor(1) as pool, ch.watch_packets() as watcher:
        for data in frames:
            ch.write(data)
        events = pool.submit(lambda: [next(watcher), next(watcher)]).result(2)
        assert events == [allblue.Packet(data) for data in frames]
    assert list(watcher) == []


def test_async_watch_packets(loopback):
    sync, _, _ = loopback

    async def run():
        async with allblue.AsyncChannel(sync) as ch, ch.watch_packets() as watcher:
            frames = [bytes([1, 2]), bytes([3, 4, 5])]
            for data in frames:
                await ch.write(data)
            assert [await watcher.__anext__() for _ in frames] == [allblue.Packet(data) for data in frames]
        assert [event async for event in watcher] == []

    asyncio.run(asyncio.wait_for(run(), 2))


def test_packet_watcher_copies_source_metadata(loopback, monkeypatch):
    ch, _, _ = loopback
    data = ffi.new("uint8_t[]", [1, 2])
    service = ffi.new("char[]", b"0000180f-0000-1000-8000-00805f9b34fb")
    characteristic = ffi.new("char[]", b"00002a19-0000-1000-8000-00805f9b34fb")
    stopped = []

    class Source:
        def allblue_channel_watch_packet_details(self, ptr, cb, ctx, watch_id):
            watch_id[0] = 17
            cb(ffi.new("allblue_packet_detail_t *", dict(data=data, length=2, kind=1,
                service_uuid=service, characteristic_uuid=characteristic)), ctx)
            return 0

        def allblue_channel_unwatch(self, ptr, watch_id):
            stopped.append(watch_id)
            return 0

    monkeypatch.setattr(ch, "_lib", Source())
    with ch.watch_packets() as watcher:
        data[0] = 9
        service[0] = characteristic[0] = b"x"
        assert next(watcher) == allblue.Packet(
            bytes([1, 2]), "0000180f-0000-1000-8000-00805f9b34fb", "00002a19-0000-1000-8000-00805f9b34fb",
            kind=allblue.PacketKind.FLOW_CONTROL,
        )
    assert stopped == [17]


def test_write_modes_and_flow_lifetime(loopback):
    ch, sink, packets = loopback
    lib = native()
    assert allblue.WriteMode.CUSTOM_FLOW == allblue.BleProfile.CUSTOM == 1000
    lib.allblue_custom_sink_push_flow_control(sink, b"\x01\x02", 2)
    ch.write(b"a", allblue.WriteMode.IVT_FF03)
    parsed = []

    def parse(data):
        parsed.append(data)
        if data[0] == 0xa6:
            return allblue.FlowDecision(new_mtu=int.from_bytes(data[1:], "little"))
        return allblue.FlowDecision(credit_delta=data[1])

    ch.set_custom_flow(allblue.CustomFlowConfig(parse, initial_credits=0))
    with ThreadPoolExecutor(1) as pool:
        future = pool.submit(ch.write, b"v" * 512, allblue.WriteMode.CUSTOM_FLOW)
        try:
            for _ in range(5):
                gc.collect()
            assert not future.done()
            for data in (b"\xa6\x80\x00", b"\xa5\x04"):
                lib.allblue_custom_sink_push_flow_control(sink, data, len(data))
            future.result(2)
        finally:
            if not future.done():
                ch.close()
    assert [len(p) for p in packets[-4:]] == [128] * 4
    ch.set_custom_flow(None)
    lib.allblue_custom_sink_push_flow_control(sink, b"\xa5\x01", 2)
    assert parsed == [b"\xa6\x80\x00", b"\xa5\x04"]
    with pytest.raises(allblue.UnsupportedError):
        ch.write(b"x", allblue.WriteMode.CUSTOM_FLOW)


def test_dual_watchers(loopback):
    sync, sink, _ = loopback

    async def run():
        async with allblue.AsyncChannel(sync) as ch:
            assert ch.max_packet_size == 182
            assert ch.state == allblue.ConnectionState.CONNECTED
            async with ch.watch() as data, ch.watch_state() as states:
                cancelled = asyncio.create_task(data.__anext__())
                await asyncio.sleep(0)
                cancelled.cancel()
                with pytest.raises(asyncio.CancelledError):
                    await cancelled
                gc.collect()
                ch.clear_read_buffer()
                assert ch.try_read() == b""
                await ch.write(b"ping")
                assert await ch.read_exact(4) == b"ping"
                async for packet in data:
                    assert packet == b"ping"
                    break
                await ch.write(b"ab")
                assert await ch.read(2) == b"ab"
                assert next(data) == b"ab"
                ch.set_custom_flow(None)
                native().allblue_custom_sink_notify_state(sink, allblue.ConnectionState.DISCONNECTED)
                assert await states.__anext__() == allblue.ConnectionState.DISCONNECTED
            assert [item async for item in data] == []
        assert ch.state == allblue.ConnectionState.DISCONNECTED

    asyncio.run(asyncio.wait_for(run(), 5))


def test_close_wakes_readers(loopback):
    ch, _, _ = loopback
    entered = threading.Event()

    def read():
        entered.set()
        return ch.read_exact(1, timeout=5)

    with ThreadPoolExecutor(2) as pool:
        watcher = ch.watch()
        watching = pool.submit(next, watcher, None)
        reading = pool.submit(read)
        assert entered.wait(1)
        ch.close()
        assert watching.result(1) is None
        with pytest.raises(allblue.DisconnectedError):
            reading.result(1)


@pytest.mark.skipif(sys.platform != "linux", reason="Linux pseudo-terminal")
def test_serial_pty():
    master, slave = os.openpty()

    async def run():
        async with await allblue.open_async(allblue.SerialEndpoint(os.ttyname(slave))) as ch:
            async with ch.watch() as watcher:
                ch.clear_read_buffer()
                await ch.write(b"from channel")
                assert select.select([master], [], [], 2)[0]
                assert os.read(master, 64) == b"from channel"
                os.write(master, b"from terminal")
                assert await ch.read_exact(13) == b"from terminal"
                received = bytearray()
                async for data in watcher:
                    received.extend(data)
                    if len(received) >= 13:
                        break
                assert received == b"from terminal"

    try:
        asyncio.run(asyncio.wait_for(run(), 5))
    finally:
        os.close(slave)
        os.close(master)


def test_flow_replacement_drains_active_parser(loopback):
    import weakref

    ch, sink, _ = loopback
    entered = threading.Event()
    release = threading.Event()
    replacing = threading.Event()

    def parse(data):
        entered.set()
        assert release.wait(5)
        return allblue.FlowDecision(credit_delta=1)

    config = allblue.CustomFlowConfig(parse)
    retained = weakref.ref(config)
    ch.set_custom_flow(config)
    del config

    def replace():
        replacing.set()
        ch.set_custom_flow(None)

    with ThreadPoolExecutor(2) as pool:
        parsing = pool.submit(native().allblue_custom_sink_push_flow_control, sink, b"a", 1)
        try:
            assert entered.wait(1)
            draining = pool.submit(replace)
            assert replacing.wait(1)
            for _ in range(3):
                gc.collect()
            assert retained() is not None
            assert not draining.done()
        finally:
            release.set()
        parsing.result(1)
        draining.result(1)
    gc.collect()
    assert retained() is None


def test_cancel_pending_async_read_preserves_next_byte(loopback):
    sync, _, _ = loopback

    async def run():
        ch = allblue.AsyncChannel(sync)
        pending = asyncio.create_task(ch.read(1, timeout=None))
        await asyncio.sleep(0.02)
        assert pending.cancel()
        with pytest.raises(allblue.ALLBlueCancelledError):
            await pending
        await ch.write(b"x")
        assert await ch.read(1, timeout=0.5) == b"x"

    asyncio.run(run())
