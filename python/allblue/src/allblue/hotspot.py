from __future__ import annotations

import asyncio
import ctypes as C
from threading import Lock
from typing import Any
from weakref import finalize

from . import _net_abi as abi
from .channel import _milliseconds
from .hotspot_state import WifiHotspotStateWatch
from .errors import ALLBlueCancelledError, UnsupportedError, cancellable, check
from .net import _binding, _decode, _uint, native_wifi
from .net_types import WifiAccessPoint, WifiHotspotConfig, WifiHotspotInfo, WifiSecurity


class WifiConnectToken:
    def __init__(self) -> None:
        self.cancelled = False
        lib = abi.library()
        self.handle = lib.allblue_wifi_cancellation_new()
        if not self.handle:
            raise MemoryError("Cannot allocate cancellation token")
        finalize(self, lib.allblue_wifi_cancellation_free, self.handle)

    def cancel(self) -> None:
        self.cancelled = True
        abi.library().allblue_wifi_cancel(self.handle)


def _radio(p: Any) -> dict[str, Any]:
    if not p:
        return {}
    r = p.contents
    return dict(bssid=_decode(r.bssid), rssi_dbm=r.rssi_dbm if r.has_rssi else None,
                frequency_mhz=r.frequency_mhz or None,
                seen_timestamp_ms=r.seen_timestamp_ms if r.has_timestamp else None)


def _info(p: Any) -> WifiHotspotInfo:
    i = p.contents
    return WifiHotspotInfo(i.ssid.decode(), i.prefix_len, _decode(i.gateway_ip), _binding(i.bind),
                           **_radio(abi.library().allblue_wifi_info_radio(p)))


class WifiHotspotSession:
    def __init__(self, handle: C.c_void_p, info: WifiHotspotInfo) -> None:
        self.info = info
        self._handle = handle
        self._lock = Lock()
        self._release = finalize(self, abi.library().allblue_wifi_session_close, handle)

    def watch_state(self) -> WifiHotspotStateWatch:
        """Iterate observed states in a with or async with block."""
        with self._lock:
            return WifiHotspotStateWatch(self._handle.value if self._release.alive else None)

    def close(self) -> None:
        with self._lock:
            check(self._release() or 0)

    def __enter__(self) -> WifiHotspotSession:
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()

    async def __aenter__(self) -> WifiHotspotSession:
        return self

    async def __aexit__(self, *exc: object) -> None:
        await asyncio.to_thread(self.close)


def native_wifi_config(config: WifiHotspotConfig, cancel_token: WifiConnectToken | None = None) -> abi.Config:
    return native_wifi(config, cancel_token.handle if cancel_token else None)


class WifiHotspot:
    @staticmethod
    def scan_access_points(timeout: float = 0) -> list[WifiAccessPoint]:
        points: list[WifiAccessPoint] = []
        cb = abi.Scanned(lambda p, _: points.append(WifiAccessPoint(
            p.contents.ssid.decode(), WifiSecurity(p.contents.security),
            **_radio(abi.library().allblue_wifi_access_point_radio(p)))))
        check(abi.library().allblue_wifi_scan(_uint(_milliseconds(timeout), 32), cb, None))
        return points

    @staticmethod
    def current_network() -> WifiHotspotInfo | None:
        infos: list[WifiHotspotInfo] = []
        cb = abi.Associated(lambda p, _: infos.append(_info(p)))
        check(abi.library().allblue_wifi_current(cb, None))
        return infos[0] if infos else None

    @staticmethod
    def connect(config: WifiHotspotConfig, cancel_token: WifiConnectToken | None = None) -> WifiHotspotSession:
        if cancel_token and cancel_token.cancelled:
            raise ALLBlueCancelledError("Wi-Fi join cancelled")
        if config.security == WifiSecurity.UNSUPPORTED:
            raise UnsupportedError("Unsupported Wi-Fi security")
        infos: list[WifiHotspotInfo] = []
        cb = abi.Associated(lambda p, _: infos.append(_info(p)))
        opts = native_wifi_config(config, cancel_token)
        out = C.c_void_p()
        lib = abi.library()
        status = lib.allblue_wifi_connect(C.byref(opts), cb, None, C.byref(out))
        if cancel_token and cancel_token.cancelled:
            if out:
                lib.allblue_wifi_session_close(out)
            raise ALLBlueCancelledError("Wi-Fi join cancelled")
        check(status)
        try:
            return WifiHotspotSession(out, infos[0])
        except BaseException:
            lib.allblue_wifi_session_close(out)
            raise


class AsyncWifiHotspot:
    @staticmethod
    async def scan_access_points(timeout: float = 0) -> list[WifiAccessPoint]:
        return await cancellable(asyncio.to_thread(WifiHotspot.scan_access_points, timeout))

    @staticmethod
    async def current_network() -> WifiHotspotInfo | None:
        return await cancellable(asyncio.to_thread(WifiHotspot.current_network))

    @staticmethod
    async def connect(config: WifiHotspotConfig, cancel_token: WifiConnectToken | None = None) -> WifiHotspotSession:
        token = cancel_token or WifiConnectToken()
        task = asyncio.create_task(asyncio.to_thread(WifiHotspot.connect, config, token))
        try:
            return await asyncio.shield(task)
        except asyncio.CancelledError as exc:
            token.cancel()
            try:
                session = await task
            except Exception:
                pass
            else:
                await asyncio.to_thread(session.close)
            raise ALLBlueCancelledError(*exc.args) from exc
