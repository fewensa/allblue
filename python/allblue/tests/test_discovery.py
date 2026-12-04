import asyncio
import gc

import pytest

import allblue
from allblue import client
from allblue._cdefs import ffi


@pytest.mark.parametrize("asynchronous", [False, True])
def test_device_watcher_callback_lifetime(monkeypatch, asynchronous):
    # Store only native addresses, as the real discovery backend does.
    addresses = []
    stopped = []

    def emit(identifier):
        record = ffi.new("allblue_device_t *")
        path = ffi.new("char[]", identifier)
        record.id = record.path = path
        record.transport = allblue.Transport.SERIAL
        cb = ffi.cast("allblue_discover_fn", addresses[0])
        cb(record, ffi.cast("void *", addresses[1]))

    class Discovery:
        def allblue_discover(self, transport, predicate, cb, ctx, out):
            assert transport == allblue.Transport.SERIAL
            addresses.extend(int(ffi.cast("uintptr_t", ptr)) for ptr in (cb, ctx))
            return 0

        def allblue_discover_stop(self, handle):
            gc.collect()
            emit(b"draining")
            stopped.append(True)

    api = Discovery()
    monkeypatch.setattr(client, "native", lambda: api)
    watcher = allblue.discover(allblue.Transport.SERIAL, filter=lambda d: d.id == "selected")
    for value in (b"filtered", b"selected"):
        gc.collect()
        emit(value)

    async def consume():
        async with watcher as events:
            async for event in events:
                return event

    if asynchronous:
        device = asyncio.run(asyncio.wait_for(consume(), 2))
    else:
        with watcher as events:
            device = next(events)
    assert device.to_endpoint().path == "selected"
    watcher.close()
    assert stopped == [True]


def test_usb_discovery_preserves_device_id():
    device = allblue.ALLBlueDevice("port-2", None, allblue.Transport.USB, allblue.UsbDetail(2, 3, 4, None))
    assert device.to_endpoint() == allblue.UsbEndpoint(2, 3, interface_number=4, device_id="port-2")


@pytest.mark.parametrize("detach, expected", [(None, 0), (False, -1), (True, 1)])
def test_usb_open_options(monkeypatch, detach, expected):
    class Usb:
        def allblue_open_with_options(self, endpoint, options, out):
            assert endpoint.kind == 3 and not options.interactive
            opts = ffi.cast("allblue_usb_open_opts_t *", endpoint.options)
            assert ffi.string(opts.device_id) == b"port-2"
            assert (opts.has_configuration_value, opts.configuration_value) == (1, 2)
            assert (opts.has_alternate_setting, opts.alternate_setting) == (1, 0)
            assert opts.detach_kernel_driver == expected
            return -2

    from allblue import open_retry
    lib = open_retry.native()
    class NativeUsb(Usb):
        def __getattr__(self, name):
            return getattr(lib, name)
    monkeypatch.setattr(open_retry, "native", NativeUsb)
    with pytest.raises(allblue.NotFoundError):
        allblue.open(allblue.UsbEndpoint(2, 3, device_id="port-2", configuration_value=2,
                                        alternate_setting=0, detach_kernel_driver=detach))
