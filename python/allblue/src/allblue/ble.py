"""Bluetooth adapter observation and capabilities of an open BLE channel."""
from __future__ import annotations

import asyncio
from dataclasses import dataclass
from enum import IntEnum
from threading import Lock
from typing import Any, Callable, Generic, TypeVar

from ._cdefs import ffi
from ._loader import native
from .channel import AsyncChannel, Channel, _milliseconds
from .errors import StatusCode, cancellable, check
from .types import WriteMode


class BleAdapterState(IntEnum):
    UNKNOWN = 0
    ON = 1
    OFF = 2
    UNAUTHORIZED = 3
    UNSUPPORTED = 4


@dataclass(frozen=True)
class BleMtu:
    att_mtu: int | None
    max_write_payload: int | None
    peer_limit: int | None
    effective_payload: int


@dataclass(frozen=True)
class BleProfileInfo:
    service_uuid: str
    write_uuid: str
    notify_uuid: str | None
    flow_uuid: str | None
    write_with_response: bool
    write_mode: WriteMode


def _mtu(out: Any) -> BleMtu:
    return BleMtu(out.att_mtu or None, out.max_write_payload or None, out.peer_limit or None, out.effective_payload)


def adapter_state() -> BleAdapterState:
    out = ffi.new("int32_t *")
    check(native().allblue_ble_adapter_state(out))
    return BleAdapterState(out[0])


async def adapter_state_async() -> BleAdapterState:
    return await asyncio.to_thread(adapter_state)


T = TypeVar("T")


class BleObserver(Generic[T]):
    """Sync and async iterator yielding an initial observation, then distinct changes."""

    def __init__(self, pointer: Any, advance: Any, ctype: str, decode: Callable[[Any], T]) -> None:
        self._lib = native()
        self._lock = Lock()
        self._handle = ffi.gc(pointer, self._lib.allblue_ble_observer_free)
        self._advance = advance
        self._ctype = ctype
        self._decode = decode

    def close(self) -> None:
        with self._lock:
            if self._handle is not None:
                self._lib.allblue_ble_observer_cancel(self._handle)
                self._handle = None

    def _next(self) -> T | None:
        with self._lock:
            handle = self._handle
        if handle is None:
            return None
        # The local managed handle stays alive across a concurrent close.
        out = ffi.new(self._ctype)
        while True:
            status = self._advance(handle, 0xffffffff, out)
            if status == StatusCode.TIMEOUT:
                continue
            if status:
                self.close()
                if status in (StatusCode.CANCELLED, StatusCode.DISCONNECTED):
                    return None
                check(status)
            return self._decode(out)

    def __iter__(self) -> BleObserver[T]:
        return self

    def __next__(self) -> T:
        value = self._next()
        if value is None:
            raise StopIteration
        return value

    def __aiter__(self) -> BleObserver[T]:
        return self

    async def __anext__(self) -> T:
        try:
            value = await asyncio.to_thread(self._next)
        except asyncio.CancelledError:
            self.close()
            raise
        if value is None:
            raise StopAsyncIteration
        return value

    def __enter__(self) -> BleObserver[T]:
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()

    async def __aenter__(self) -> BleObserver[T]:
        return self

    async def __aexit__(self, *exc: object) -> None:
        self.close()


def watch_adapter_state() -> BleObserver[BleAdapterState]:
    lib = native()
    out = ffi.new("allblue_ble_observer_t **")
    check(lib.allblue_ble_watch_adapter_state(out))
    return BleObserver(out[0], lib.allblue_ble_adapter_state_next, "int32_t *", lambda p: BleAdapterState(p[0]))


class BleChannel(Channel):
    def read_characteristic(self, characteristic_uuid: str, service_uuid: str | None = None,
                            timeout: float = 2.0) -> bytes:
        if "\x00" in characteristic_uuid or (service_uuid is not None and "\x00" in service_uuid):
            raise ValueError("Embedded NUL in UUID")
        buf = ffi.new("uint8_t[512]")
        count = ffi.new("size_t *")
        check(self._lib.allblue_ble_read_characteristic(self._live(),
              ffi.NULL if service_uuid is None else service_uuid.encode(), characteristic_uuid.encode(),
              buf, len(buf), _milliseconds(timeout), count))
        return bytes(ffi.buffer(buf, count[0]))

    def mtu(self) -> BleMtu:
        out = ffi.new("allblue_ble_mtu_t *")
        check(self._lib.allblue_ble_mtu(self._live(), out))
        return _mtu(out)

    def watch_mtu(self) -> BleObserver[BleMtu]:
        out = ffi.new("allblue_ble_observer_t **")
        check(self._lib.allblue_ble_watch_mtu(self._live(), out))
        return BleObserver(out[0], self._lib.allblue_ble_mtu_next, "allblue_ble_mtu_t *", _mtu)

    def profile_info(self) -> BleProfileInfo:
        out = ffi.new("allblue_ble_profile_info_t *")
        check(self._lib.allblue_ble_profile_info(self._live(), out))
        def uuid(value: Any) -> str:
            return bytes(ffi.string(value)).decode("ascii")
        return BleProfileInfo(uuid(out.service_uuid), uuid(out.write_uuid), uuid(out.notify_uuid) or None,
                              uuid(out.flow_uuid) or None, bool(out.write_with_response), WriteMode(out.write_mode))

    def _as_async(self) -> AsyncBleChannel:
        return AsyncBleChannel(self)

    def __enter__(self) -> BleChannel:
        return self


class AsyncBleChannel(AsyncChannel):
    _channel: BleChannel

    def __init__(self, channel: BleChannel) -> None:
        super().__init__(channel)

    async def read_characteristic(self, characteristic_uuid: str, service_uuid: str | None = None,
                                  timeout: float = 2.0) -> bytes:
        return await cancellable(asyncio.to_thread(self._channel.read_characteristic, characteristic_uuid, service_uuid, timeout))

    async def mtu(self) -> BleMtu:
        return await asyncio.to_thread(self._channel.mtu)

    def watch_mtu(self) -> BleObserver[BleMtu]:
        return self._channel.watch_mtu()

    async def profile_info(self) -> BleProfileInfo:
        return await asyncio.to_thread(self._channel.profile_info)

    async def __aenter__(self) -> AsyncBleChannel:
        return self
