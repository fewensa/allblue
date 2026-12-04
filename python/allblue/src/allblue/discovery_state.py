from __future__ import annotations

import asyncio
from threading import Lock

from ._cdefs import ffi
from ._loader import native
from .errors import check
from .types import Transport


def is_discovering(transport: Transport = Transport.ALL) -> bool:
    value = ffi.new("uint8_t *")
    check(native().allblue_is_discovering(transport, value))
    return bool(value[0])


class DiscoveryStateWatcher:
    """Iterate the initial state and transitions in a with or async with block."""

    def __init__(self, transport: Transport) -> None:
        self._lib = native()
        self._lock = Lock()
        out = ffi.new("allblue_discovery_state_watcher_t **")
        check(self._lib.allblue_watch_discovery_state(transport, out))
        self._handle = ffi.gc(out[0], self._lib.allblue_discovery_state_free)

    def close(self) -> None:
        with self._lock:
            if self._handle is not None:
                self._lib.allblue_discovery_state_stop(self._handle)
                self._handle = None

    def _next(self) -> bool | None:
        # Keep a reference across the blocking call even if close drops ownership.
        with self._lock:
            handle = self._handle
        if handle is None:
            return None
        value = ffi.new("int32_t *")
        check(self._lib.allblue_discovery_state_next(handle, 1, value))
        return None if value[0] < 0 else bool(value[0])

    def __enter__(self) -> DiscoveryStateWatcher:
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()

    async def __aenter__(self) -> DiscoveryStateWatcher:
        return self

    async def __aexit__(self, *exc: object) -> None:
        self.close()

    def __iter__(self) -> DiscoveryStateWatcher:
        return self

    def __next__(self) -> bool:
        value = self._next()
        if value is None:
            raise StopIteration
        return value

    def __aiter__(self) -> DiscoveryStateWatcher:
        return self

    async def __anext__(self) -> bool:
        try:
            value = await asyncio.to_thread(self._next)
        except asyncio.CancelledError:
            self.close()
            raise
        if value is None:
            raise StopAsyncIteration
        return value


def watch_discovery_state(transport: Transport = Transport.ALL) -> DiscoveryStateWatcher:
    return DiscoveryStateWatcher(transport)
