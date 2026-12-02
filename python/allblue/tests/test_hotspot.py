import asyncio
import ctypes as C

import allblue as ab
from allblue import _net_abi as abi


def test_hotspot_ownership_and_async_facade(monkeypatch):
    info = abi.Info(b"test", 24, None, abi.Binding(b"test-if", 3, b"127.0.0.1", 4))
    closed = []

    class Radio:
        def allblue_wifi_scan(self, timeout, callback, ctx):
            assert timeout == 250
            callback(C.pointer(abi.Point(b"test", 1)), ctx)
            return 0

        def allblue_wifi_current(self, callback, ctx):
            return 0

        def allblue_wifi_connect(self, opts, callback, ctx, out):
            cfg = C.cast(opts, C.POINTER(abi.Config)).contents
            assert cfg.struct_size == C.sizeof(abi.Config)
            assert (cfg.ssid, cfg.match_prefix, cfg.persistent, cfg.security) == (b"te", 1, 0, 1)
            callback(C.pointer(info), ctx)
            C.cast(out, C.POINTER(C.c_void_p))[0] = 123
            return 0

        def allblue_wifi_session_close(self, handle):
            closed.append(handle.value)
            return 0

    monkeypatch.setattr(abi, "library", Radio)
    config = ab.WifiHotspotConfig("te", ab.SsidMatch.PREFIX, security=ab.WifiSecurity.WPA2_PERSONAL)

    async def run():
        assert await ab.AsyncWifiHotspot.current_network() is None
        assert await ab.AsyncWifiHotspot.scan_access_points(0.25) == [
            ab.WifiAccessPoint("test", ab.WifiSecurity.WPA2_PERSONAL)]
        async with await ab.AsyncWifiHotspot.connect(config) as session:
            assert session.info.bind == ab.NetworkBinding("test-if", 3, "127.0.0.1", 4)
            assert session.info.gateway_ip is None
        session.close()

    asyncio.run(run())
    assert closed == [123]
