import pytest

from allblue import Channel
from allblue._cdefs import ffi
from allblue._loader import native


@pytest.fixture
def loopback():
    lib = native()
    packets = []
    sinks = []
    table = ffi.new("allblue_custom_driver_vtable_t *")
    table.struct_size = ffi.sizeof(table[0])

    def write(ctx, data, length, written):
        packets.append(bytes(ffi.buffer(data, length)))
        lib.allblue_custom_sink_push_data(sinks[0], data, length)
        written[0] = length
        return 0

    def destroy(ctx):
        lib.allblue_custom_sink_free(sinks.pop())

    handlers = {
        "on_bind_sink": lambda ctx, sink: sinks.append(sink),
        "max_packet_size": lambda ctx: 182,
        "is_write_ready": lambda ctx: 1,
        "write_packet": write, "close": lambda ctx: 0, "destroy": destroy,
    }
    pins = []
    for field, handler in handlers.items():
        callback = ffi.callback(ffi.typeof(getattr(table, field)), handler)
        setattr(table, field, callback)
        pins.append(callback)
    out = ffi.new("allblue_channel_t **")
    assert lib.allblue_open_custom(table, 4096, 2, out) == 0
    # A traceback can retain the native handle past fixture teardown.
    # Tie the custom vtable callbacks to the pointer given to the SDK.
    pointer = ffi.gc(out[0], lambda _: pins.clear())
    with Channel(pointer) as ch:
        yield ch, sinks[0], packets
    assert not sinks

@pytest.fixture
def intercept_open(monkeypatch):
    """Replace only the access/open dispatcher; keep real native control ownership."""
    from unittest.mock import Mock
    from allblue import open_retry

    lib = Mock(wraps=open_retry.native())
    monkeypatch.setattr(open_retry, "native", lambda: lib)
    return lib.allblue_open_with_options
