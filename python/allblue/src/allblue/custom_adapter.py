"""CFFI bridge for a single externally owned driver attachment."""
from __future__ import annotations

from concurrent.futures import Future, TimeoutError as FutureTimeout
from threading import Thread
from typing import Any, Callable

from ._cdefs import ffi
from ._loader import native
from .ble import BleChannel
from .channel import Channel
from .custom import CustomDriver, CustomEndpoint, CustomGatt, DriverOwnership, DriverSink, DriverWriteControl, DriverWriteResult
from .errors import InvalidArgError, StatusCode, TimeoutError, _ERRORS, check
from .open_retry import _OpenControl


def _status(error: BaseException) -> int:
    for code, cls in _ERRORS.items():
        if isinstance(error, cls):
            return int(code)
    return int(StatusCode.IO)


# Native drops its context after the last in-flight operation or prepared ticket.
_contexts: dict[int, Any] = {}


class _Attachment:
    def __init__(self, endpoint: CustomEndpoint) -> None:
        self.driver = endpoint.driver
        self.sink: DriverSink | None = None
        self.pins: list[Any] = []
        self.table = ffi.new("allblue_custom_driver_v2_t *")
        self.table.struct_size = ffi.sizeof(self.table[0])
        self.table.framing = self.driver.framing
        self.table.confirmation = self.driver.confirmation
        self.table.observes_submission = self.driver.observes_submission
        self.register(self.table, "attach", self.attach)
        self.register(self.table, "detach", self.detach)
        self.register(self.table, "max_packet_size", lambda: self.driver.max_packet_size, error=0)
        self.register(self.table, "is_write_ready", lambda: int(self.driver.write_ready), error=0)
        self.register(self.table, "write_packet", self.write)
        if endpoint.ownership == DriverOwnership.TRANSFERRED:
            if type(self.driver).close is CustomDriver.close:
                raise InvalidArgError("Transferred driver requires close")
            self.register(self.table, "close", self.driver.close)
        self.register(self.table, "destroy", lambda: _contexts.pop(id(self), None))
        self.gatt = self.driver.gatt
        if self.gatt is not None:
            self.gatt_table(self.gatt)

    def register(self, table: Any, field: str, fn: Callable[..., Any], *, error: int | None = None) -> None:
        signature = ffi.typeof(getattr(table, field))
        def invoke(_: Any, *args: Any) -> Any:
            try:
                result = fn(*args)
                return None if signature.result.kind == "void" else (0 if result is None else result)
            except BaseException as exc:
                if signature.result.kind == "void":
                    return None
                return error if error is not None else _status(exc)

        callback = ffi.callback(signature, invoke)
        self.pins.append(callback)
        setattr(table, field, callback)

    def attach(self, ptr: Any) -> None:
        self.sink = DriverSink(ptr)
        self.driver.attach(self.sink)

    def detach(self, _: Any) -> None:
        sink = self.sink
        if sink is not None:
            try:
                self.driver.detach(sink)
            finally:
                sink._ptr = None
                self.sink = None

    def write(self, data: Any, count: int, request: Any, written: Any, uncertain: Any) -> int:
        control = DriverWriteControl(request)
        try:
            result = self.driver.write_packet(bytes(ffi.buffer(data, count)), control)
            if isinstance(result, int):
                result = DriverWriteResult(result)
            if not 0 <= result.confirmed_bytes <= count:
                return StatusCode.INVALID_ARG
            written[0], uncertain[0] = result.confirmed_bytes, result.delivery_unknown
            return result.status
        finally:
            control._expire()

    def gatt_table(self, provider: CustomGatt) -> None:
        table = ffi.new("allblue_custom_gatt_t *")
        table.struct_size = ffi.sizeof(table[0])
        table.observes_mtu = provider.observes_mtu

        def profile(out: Any) -> None:
            p = provider.profile_info()
            for field in ("service_uuid", "write_uuid", "notify_uuid", "flow_uuid"):
                text = (getattr(p, field) or "").encode("ascii")
                if len(text) > 36 or b"\0" in text:
                    raise InvalidArgError("Invalid GATT profile UUID")
                setattr(out, field, text)
            out.write_with_response, out.write_mode = p.write_with_response, p.write_mode

        def read(service: Any, characteristic: Any, ms: int, data: Any, cap: int, count: Any) -> int:
            value = provider.read_value(ffi.string(characteristic).decode("ascii"),
                                        ffi.string(service).decode("ascii") if service else None, ms / 1000)
            if len(value) > cap:
                return StatusCode.PACKET_TOO_BIG
            ffi.memmove(data, value, len(value))
            count[0] = len(value)
            return StatusCode.OK

        def mtu(peer: int, out: Any) -> None:
            m = provider.mtu(peer or None)
            out.att_mtu, out.max_write_payload = m.att_mtu or 0, m.max_write_payload or 0
            out.peer_limit, out.effective_payload = m.peer_limit or 0, m.effective_payload

        self.register(table, "profile_info", profile)
        self.register(table, "read_value", read)
        self.register(table, "mtu", mtu)
        self.pins.append(table)
        self.table.gatt = table


def _remaining(control: _OpenControl) -> float | None:
    out = ffi.new("uint32_t *")
    check(native().allblue_open_control_remaining(control.handle, out))
    return None if out[0] == 0xffffffff else out[0] / 1000


def _attach(endpoint: CustomEndpoint, control: _OpenControl) -> Channel:
    bridge = _Attachment(endpoint)
    lib = native()
    out = ffi.new("allblue_channel_t **")
    _remaining(control)
    _contexts[id(bridge)] = bridge
    try:
        check(lib.allblue_open_custom_v2(bridge.table, endpoint.ownership, endpoint.read_buffer_capacity,
                                        endpoint.write_mode, out))
    except BaseException:
        _contexts.pop(id(bridge), None)
        raise
    channel = (BleChannel if bridge.gatt is not None else Channel)(out[0])
    try:
        _remaining(control)
    except BaseException:
        channel.close()
        raise
    return channel


def open_custom(endpoint: CustomEndpoint, control: _OpenControl) -> Channel:
    remaining = _remaining(control)
    if remaining is None:
        return _attach(endpoint, control)
    result: Future[Channel] = Future()
    def attempt() -> None:
        try:
            result.set_result(_attach(endpoint, control))
        except BaseException as exc:
            result.set_exception(exc)

    Thread(target=attempt, daemon=True).start()
    try:
        return result.result(timeout=remaining)
    except FutureTimeout:
        if result.done():
            # A provider may itself have returned a timeout.
            return result.result()
        def discard(done: Future[Channel]) -> None:
            if done.exception() is None:
                done.result().close()
        result.add_done_callback(discard)
        raise TimeoutError("Custom driver attachment timed out") from None
