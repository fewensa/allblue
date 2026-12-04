"""Bluetooth Classic ExternalAccessory preparation and attachment events."""
from __future__ import annotations

import asyncio
from dataclasses import dataclass
from threading import Lock

from ._cdefs import ffi
from ._loader import native
from .channel import _milliseconds
from .endpoints import ALLBlueDevice
from .errors import cancellable, check


@dataclass(frozen=True)
class AccessoryEvent:
    attached: bool
    device: ALLBlueDevice


def show_accessory_picker(*, timeout: float = 60) -> None:
    """Show the iOS picker from a background thread, then refresh Classic devices."""
    check(native().allblue_classic_show_accessory_picker(_milliseconds(timeout)))


async def show_accessory_picker_async(*, timeout: float = 60) -> None:
    await cancellable(asyncio.to_thread(show_accessory_picker, timeout=timeout))


class AccessoryWatcher:
    """Read attachment events in a with or async with block."""

    def __init__(self) -> None:
        self._lib = native()
        self._lock = Lock()
        out = ffi.new("struct allblue_accessory_watcher **")
        check(self._lib.allblue_classic_watch_accessories(out))
        self._handle = ffi.gc(out[0], self._lib.allblue_classic_accessory_free)

    def close(self) -> None:
        with self._lock:
            if self._handle is not None:
                self._lib.allblue_classic_accessory_stop(self._handle)
                self._handle = None

    def _next(self) -> AccessoryEvent | None:
        from .client import _device

        # The local reference keeps the handle alive until the blocking read returns.
        with self._lock:
            handle = self._handle
        if handle is None:
            return None
        attached = ffi.new("uint8_t *")
        device = ffi.new("allblue_device_t **")
        check(self._lib.allblue_classic_accessory_next(handle, 1, attached, device))
        if not device[0]:
            return None
        try:
            return AccessoryEvent(bool(attached[0]), _device(device[0]))
        finally:
            self._lib.allblue_devices_free(device[0], 1)

    def __enter__(self) -> AccessoryWatcher:
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()

    async def __aenter__(self) -> AccessoryWatcher:
        return self

    async def __aexit__(self, *exc: object) -> None:
        self.close()

    def __iter__(self) -> AccessoryWatcher:
        return self

    def __next__(self) -> AccessoryEvent:
        event = self._next()
        if event is None:
            raise StopIteration
        return event

    def __aiter__(self) -> AccessoryWatcher:
        return self

    async def __anext__(self) -> AccessoryEvent:
        try:
            event = await cancellable(asyncio.to_thread(self._next))
        except asyncio.CancelledError:
            self.close()
            raise
        if event is None:
            raise StopAsyncIteration
        return event


def watch_accessories() -> AccessoryWatcher:
    """Observe subsequent events. Query Classic devices for the initial snapshot."""
    return AccessoryWatcher()
