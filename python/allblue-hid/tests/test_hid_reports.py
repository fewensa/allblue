import asyncio
import gc

import pytest

from allblue_hid import ALLBlueHidDevice
from allblue_hid._cdefs import ffi
from allblue_hid._loader import native


@pytest.fixture
def device():
    lib = native()
    sinks = []
    features = {}
    table = ffi.new("allblue_hid_custom_vtable_t *")
    table.struct_size = ffi.sizeof(table[0])

    def output(ctx, report_id, data, length, count):
        count[0] = length
        return lib.allblue_hid_input_sink_push(sinks[0], report_id, data, length)

    def send(ctx, report_id, data, length):
        features[report_id] = bytes(ffi.buffer(data, length))
        return 0

    def get(ctx, report_id, data, length, count):
        payload = features[report_id]
        if len(payload) > length:
            return -6
        ffi.memmove(data, payload, len(payload))
        count[0] = len(payload)
        return 0

    handlers = {"bind": lambda ctx, sink: sinks.append(sink),
                "destroy": lambda ctx: lib.allblue_hid_input_sink_free(sinks.pop()),
                "write_output": output, "send_feature": send, "get_feature": get}
    pins = []
    for name, handler in handlers.items():
        cb = ffi.callback(ffi.typeof(getattr(table, name)), handler)
        setattr(table, name, cb)
        pins.append(cb)
    out = ffi.new("allblue_hid_device_t **")
    assert lib.allblue_hid_open_custom(table, out) == 0
    # A traceback can retain the native handle past fixture teardown.
    # Tie the custom vtable callbacks to the pointer given to the SDK.
    pointer = ffi.gc(out[0], lambda _: pins.clear())
    with ALLBlueHidDevice(pointer) as dev:
        yield dev
    assert not sinks


def test_clear_read_buffer(device):
    device.write_output_report(1, b"old")
    device.clear_read_buffer()
    device.write_output_report(2, b"new")
    assert device.read_input_report(timeout=0) == (2, b"new")


@pytest.mark.parametrize("report_id", [0, 2])
def test_report_round_trip(device, report_id):
    async def run():
        async with device.watch_input_reports() as reports:
            with device.watch_input_reports() as sync:
                for _ in range(3):
                    gc.collect()
                data = bytes([0, report_id, 0xff])
                assert device.write_output_report(report_id, memoryview(data)) == len(data)
                with pytest.raises(ValueError):
                    device.read_input_report(max_length=1)
                assert device.read_input_report() == (report_id, data)
                assert await reports.__anext__() == (report_id, data)
                assert next(sync) == (report_id, data)
                device.send_feature_report(report_id, data)
                assert device.get_feature_report(report_id) == data
            device.write_output_report(report_id, b"")
            assert await reports.__anext__() == (report_id, b"")
        assert list(sync) == []
        assert [x async for x in reports] == []

    asyncio.run(asyncio.wait_for(run(), 5))


def test_discovery_copies_borrowed_fields(monkeypatch):
    from allblue_hid import device as binding

    class Discovery:
        def __init__(self):
            self.ready = None
            self.item = ffi.NULL
            self.status = 0
            self.stopped = False

        def allblue_hid_discover_watcher_open(self, cap, cb, ctx, out):
            self.ready = cb
            out[0] = ffi.cast("allblue_hid_discover_watcher_t *", 1)
            return 0

        def allblue_hid_discover_watcher_try_next(self, handle, out):
            out[0], self.item = self.item, ffi.NULL
            return self.status

        def allblue_hid_devices_free(self, item, count):
            assert count == 1

        def allblue_hid_discover_watcher_close(self, handle):
            self.stopped = True

        def allblue_hid_last_error_message(self):
            return ffi.new("char[]", b"arrival monitor failed")

    api = Discovery()
    monkeypatch.setattr(binding, "native", lambda: api)
    with ALLBlueHidDevice.discover(filter=lambda info: info.vid == 42) as watcher:
        info = ffi.new("allblue_hid_info_t *")
        name = ffi.new("char[]", b"sample")
        info.id = info.path = name
        info.vid = 42
        api.item = info
        api.ready(ffi.NULL)
        name[0] = b"x"
        api.status = -9
        api.ready(ffi.NULL)

        async def receive():
            assert (await anext(watcher)).path == "sample"
            with pytest.raises(OSError):
                await anext(watcher)

        asyncio.run(asyncio.wait_for(receive(), 1))
    assert api.stopped
