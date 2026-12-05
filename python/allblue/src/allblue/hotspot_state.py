from __future__ import annotations

import asyncio
from enum import IntEnum
from threading import Lock

from ._cdefs import ffi
from ._loader import native
from .errors import TimeoutError, UnsupportedError, check


class WifiHotspotState(IntEnum):
    CONNECTED = 0
    UNKNOWN = 1
    LOST = 2


class WifiHotspotStateWatch:
    """An owned watch that can be read synchronously or asynchronously."""

    def __init__(self, session: int | None) -> None:
        self._lock = Lock()
        self._handle = None
        if session is not None:
            lib = native()
            try:
                begin = lib.allblue_wifi_session_watch_state
                self._next_state = lib.allblue_wifi_state_next
                self._cancel = lib.allblue_wifi_state_cancel
                free = lib.allblue_wifi_state_free
            except AttributeError as error:
                raise UnsupportedError("Native hotspot state observation is unavailable") from error
            out = ffi.new("allblue_wifi_state_watch_t **")
            check(begin(ffi.cast("allblue_wifi_session_t *", session), out))
            self._handle = ffi.gc(out[0], free)

    def cancel(self) -> None:
        with self._lock:
            if self._handle is not None:
                self._cancel(self._handle)
                self._handle = None

    def _next(self) -> WifiHotspotState | None:
        with self._lock:
            # Keep the CFFI owner alive until a concurrent cancelled read returns.
            handle = self._handle
        if handle is None:
            return None
        value = ffi.new("int32_t *")
        while True:
            try:
                check(self._next_state(handle, 0xFFFFFFFF, value))
                return None if value[0] < 0 else WifiHotspotState(value[0])
            except TimeoutError:
                continue

    def __enter__(self) -> WifiHotspotStateWatch:
        return self

    def __exit__(self, *exc: object) -> None:
        self.cancel()

    async def __aenter__(self) -> WifiHotspotStateWatch:
        return self

    async def __aexit__(self, *exc: object) -> None:
        self.cancel()

    def __iter__(self) -> WifiHotspotStateWatch:
        return self

    def __next__(self) -> WifiHotspotState:
        value = self._next()
        if value is None:
            raise StopIteration
        return value

    def __aiter__(self) -> WifiHotspotStateWatch:
        return self

    async def __anext__(self) -> WifiHotspotState:
        try:
            value = await asyncio.to_thread(self._next)
        except asyncio.CancelledError:
            self.cancel()
            raise
        if value is None:
            raise StopAsyncIteration
        return value
