import asyncio
import ctypes as C

import pytest

import allblue as ab
from allblue import _net_abi as abi


def test_hotspot_ownership_and_async_facade(monkeypatch):
    info = abi.Info(b"test", 24, None, abi.Binding(b"test-if", 3, b"127.0.0.1", 4))
    closed = []

    measurements = abi.Radio(b"01:23:45:67:89:ab", -42, 1, 1, 2412, 0, 1)
    class Radio:
        def allblue_wifi_cancellation_new(self): return 100
        def allblue_wifi_cancellation_free(self, token): assert token == 100
        def allblue_wifi_access_point_radio(self, p): return C.pointer(measurements)
        def allblue_wifi_info_radio(self, p): return C.pointer(measurements)

        def allblue_wifi_scan(self, timeout, callback, ctx):
            assert timeout == 250
            callback(C.pointer(abi.Point(b"test", 3)), ctx)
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
            ab.WifiAccessPoint("test", ab.WifiSecurity.UNSUPPORTED, bssid="01:23:45:67:89:ab",
                               rssi_dbm=-42, frequency_mhz=2412, seen_timestamp_ms=0)]
        async with await ab.AsyncWifiHotspot.connect(config) as session:
            assert session.info.bind == ab.NetworkBinding("test-if", 3, "127.0.0.1", 4)
            assert session.info.gateway_ip is None
            assert session.info.band == ab.WifiBand.BAND_2_GHZ
        session.close()

    asyncio.run(run())
    assert closed == [123]


def test_missing_association_info_closes_handle_and_preserves_error(monkeypatch):
    closed = []

    class Radio:
        def allblue_wifi_connect(self, opts, callback, ctx, out):
            C.cast(out, C.POINTER(C.c_void_p))[0] = 123
            return 0

        def allblue_wifi_session_close(self, handle):
            closed.append(handle.value)
            return 0

    monkeypatch.setattr(abi, "library", Radio)
    with pytest.raises(IndexError):
        ab.WifiHotspot.connect(ab.WifiHotspotConfig("test"))
    assert closed == [123]


def test_async_task_cancellation_signals_native_join(monkeypatch):
    from threading import Event

    started, cancelled = Event(), Event()

    class Radio:
        def allblue_wifi_cancellation_new(self): return 42
        def allblue_wifi_cancellation_free(self, token): assert token == 42
        def allblue_wifi_cancel(self, token):
            assert token == 42
            cancelled.set()
        def allblue_wifi_connect(self, opts, callback, ctx, out):
            assert C.cast(opts, C.POINTER(abi.Config)).contents.cancellation == 42
            started.set()
            assert cancelled.wait(3)
            return -5

    monkeypatch.setattr(abi, "library", Radio)

    async def run():
        task = asyncio.create_task(ab.AsyncWifiHotspot.connect(ab.WifiHotspotConfig("test")))
        assert await asyncio.to_thread(started.wait, 2)
        task.cancel()
        with pytest.raises(ab.ALLBlueCancelledError) as error:
            await asyncio.wait_for(task, 2)
        assert error.value.code == ab.ErrorCode.CANCELLED == -11
        assert cancelled.is_set()

    asyncio.run(run())


def test_wire_cancellation_and_unsupported_join():
    from allblue.errors import check

    with pytest.raises(ab.ALLBlueCancelledError):
        check(-11)
    assert ab.WifiSecurity.UNSUPPORTED == 3
    with pytest.raises(ab.UnsupportedError):
        ab.WifiHotspot.connect(ab.WifiHotspotConfig("test", security=ab.WifiSecurity.UNSUPPORTED))
