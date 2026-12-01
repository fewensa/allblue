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
