"""Explicit process-default route ownership for unrelated sockets and OS DNS."""
from __future__ import annotations

import asyncio
import ctypes as C
from threading import Lock
from weakref import finalize
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from .hotspot import WifiConnectToken

from . import _net_abi as abi
from .errors import ALLBlueCancelledError, InvalidArgError, UnsupportedError, check
from .net_types import NetworkBinding, WifiHotspotConfig


class ProcessNetworkBinding:
    def __init__(self, handle: C.c_void_p) -> None:
        self._handle = handle
        self._lock = Lock()
        self._free = finalize(self, abi.library().allblue_process_network_free, handle)

    @classmethod
    def acquire(cls, *, wifi: WifiHotspotConfig | None = None, binding: NetworkBinding | None = None,
                interactive: bool = False) -> ProcessNetworkBinding:
        return cls._acquire(wifi, binding, interactive, None)

    @classmethod
    def _acquire(cls, wifi: WifiHotspotConfig | None, binding: NetworkBinding | None,
                 interactive: bool, cancel_token: WifiConnectToken | None) -> ProcessNetworkBinding:
        from .hotspot import native_wifi_config
        from .net import _bind
        if (wifi is None) == (binding is None):
            raise InvalidArgError("Select exactly one Wi-Fi configuration or network binding")
        lib = abi.library()
        if not hasattr(lib, "allblue_process_network_free"):
            raise UnsupportedError("The loaded native library cannot acquire a process route")
        out = C.c_void_p()
        if wifi is not None:
            config = native_wifi_config(wifi, cancel_token)
            check(lib.allblue_process_network_acquire_wifi(C.byref(config), interactive, C.byref(out)))
        else:
            check(lib.allblue_process_network_acquire(_bind(binding), C.byref(out)))
        return cls(out)

    @classmethod
    async def acquire_async(cls, *, wifi: WifiHotspotConfig | None = None,
                            binding: NetworkBinding | None = None, interactive: bool = False) -> ProcessNetworkBinding:
        from .hotspot import WifiConnectToken
        cancel = WifiConnectToken() if wifi is not None else None
        task = asyncio.create_task(asyncio.to_thread(cls._acquire, wifi, binding, interactive, cancel))
        try:
            return await asyncio.shield(task)
        except asyncio.CancelledError as exc:
            if cancel is not None:
                cancel.cancel()
            try:
                lease = await task
            except (Exception, asyncio.CancelledError):
                pass
            else:
                await asyncio.to_thread(lease.close)
            raise ALLBlueCancelledError(*exc.args) from exc

    def close(self) -> None:
        with self._lock:
            if self._free.alive:
                check(abi.library().allblue_process_network_release(self._handle))
                self._free.detach()

    def __enter__(self) -> ProcessNetworkBinding:
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()

    async def __aenter__(self) -> ProcessNetworkBinding:
        return self

    async def __aexit__(self, *exc: object) -> None:
        await asyncio.to_thread(self.close)
