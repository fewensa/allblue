import asyncio
import dataclasses
import os
from pathlib import Path

import pytest

import allblue
from allblue import ble, client
from allblue._cdefs import ffi


@pytest.mark.parametrize("configured", [True, False])
def test_ble_open_fields(intercept_open, configured):
    def inspect(endpoint, options, out):
        assert endpoint.kind == 1 and not options.interactive
        opts = ffi.cast("allblue_ble_open_opts_t *", endpoint.options)
        assert opts.struct_size == ffi.sizeof("allblue_ble_open_opts_t")
        assert opts.preferred_mtu == (247 if configured else 0)
        assert opts.write_stall_timeout_ms == (3000 if configured else 0)
        assert opts.inter_chunk_delay_ms == (8 if configured else 0)
        assert opts.ivt_fallback_on_credit_timeout == int(configured)
        assert opts.profile_candidate_count == int(configured)
        if configured:
            sel = opts.profile_candidates[0]
            assert sel.service.kind == 1 and ffi.string(sel.service.value) == b"0000ff00"
            assert sel.write.kind == 2 and ffi.string(sel.write.value) == b"0000ff02-*"
            assert not sel.notify.value and not sel.flow.value
        return -2

    intercept_open.side_effect = inspect
    opts = dict(preferred_mtu=247, write_stall_timeout=3, inter_chunk_delay=0.008,
                ivt_fallback_on_credit_timeout=True, profile_candidates=(candidate(),)) if configured else {}
    with pytest.raises(allblue.NotFoundError):
        allblue.open(allblue.BleEndpoint("unit", **opts))


def candidate():
    return allblue.BleProfileCandidate(allblue.BleUuidMatch.prefix("0000ff00"),
                                       allblue.BleUuidMatch.pattern("0000ff02-*"))


def test_invalid_preference():
    for value in (0, 22, 518):
        with pytest.raises(ValueError):
            allblue.BleEndpoint("unit", preferred_mtu=value)


@pytest.mark.skipif("ALLBLUE_FIXTURE_BLE_ID" not in os.environ, reason="requires private ble_sdk_fixture")
def test_public_native_bluez():
    assert ble.adapter_state() == allblue.BleAdapterState.ON
    with ble.watch_adapter_state() as changes:
        assert next(changes) == allblue.BleAdapterState.ON
    assert list(changes) == []
    device, = allblue.devices(allblue.Transport.BLE)
    assert device.id == os.environ["ALLBLUE_FIXTURE_BLE_ID"]
    assert device.detail.address == device.id
    assert device.detail.local_name == "Broadcast name"
    assert device.detail.tx_power_dbm == -12
    assert device.detail.manufacturer_records == (allblue.BleManufacturerRecord(42, b"\x01\x02\x03"),)
    assert device.detail.service_data == {"180f": b"\x00\x64"}
    with allblue.discover(allblue.Transport.BLE) as devices:
        assert next(devices).detail == device.detail
    endpoint = dataclasses.replace(device.to_endpoint(), profile_candidates=(candidate(),),
                                   inter_chunk_delay=.008, override_chunk_size=2)
    with allblue.open(endpoint) as channel:
        assert isinstance(channel, allblue.BleChannel)
        assert channel.read_characteristic("ff04") == bytes([1, 2, 3])
        with pytest.raises(allblue.NotFoundError):
            channel.read_characteristic("1801", service_uuid="ff00")
        assert channel.profile_info().write_uuid.startswith("0000ff02-")
        assert channel.mtu().effective_payload == 2
        with channel.watch_mtu() as limits:
            assert next(limits) == channel.mtu()
        channel.write(b"abcde")

    async def consume():
        assert await ble.adapter_state_async() == allblue.BleAdapterState.ON
        async with ble.watch_adapter_state() as changes:
            assert await changes.__anext__() == allblue.BleAdapterState.ON
            pending = asyncio.create_task(changes.__anext__())
            await asyncio.sleep(.01)
            pending.cancel()
            with pytest.raises(asyncio.CancelledError):
                await pending
        async with await allblue.open_async(endpoint) as ch:
            assert isinstance(ch, allblue.AsyncBleChannel)
            assert await ch.read_characteristic("ff04", service_uuid="ff00") == b"\x01\x02\x03"
            assert (await ch.profile_info()).service_uuid.startswith("0000ff00-")
            assert (await ch.mtu()).effective_payload == 2
            await ch.write(b"abcde")
    asyncio.run(asyncio.wait_for(consume(), 5))


@pytest.mark.skipif("ALLBLUE_FIXTURE_BLE_ID" not in os.environ, reason="requires private ble_sdk_fixture")
@pytest.mark.parametrize("fallback", [False, True])
def test_native_ivt_credit_exhaustion(fallback):
    endpoint = allblue.BleEndpoint(os.environ["ALLBLUE_FIXTURE_BLE_ID"], profile=allblue.BleProfile.IVT_FF00,
                                   write_mode=allblue.WriteMode.IVT_FF03, override_chunk_size=2,
                                   write_stall_timeout=.06, ivt_fallback_on_credit_timeout=fallback)
    # The reference D-Bus service grants seven credits on FF03 subscription.
    packet_log = Path(os.environ["ALLBLUE_FIXTURE_BLE_PACKETS"])
    previous = len(packet_log.read_text().splitlines())
    with allblue.open(endpoint) as channel:
        payload = bytes(range(17))
        if fallback:
            channel.write(payload)
        else:
            with pytest.raises(allblue.TimeoutError):
                channel.write(payload)
    delivered = packet_log.read_text().splitlines()[previous:]
    expected = payload if fallback else payload[:14]
    assert delivered == [expected[i:i+2].hex() for i in range(0, len(expected), 2)]


def test_snapshot_copies_duplicate_company_ids_before_native_free(monkeypatch):
    item = ffi.new("allblue_device_t[]", 1)
    identifier = ffi.new("char[]", b"opaque-id")
    name = ffi.new("char[]", b"local\0\0")
    display = ffi.new("char[]", b"printer\0padding")
    payload = ffi.new("uint8_t[]", b"ab")
    item[0].id = identifier
    item[0].name = display
    item[0].transport = allblue.Transport.BLE
    item[0].manufacturer_company_id = 42
    item[0].manufacturer_data = payload
    item[0].manufacturer_data_len = 2

    class Native:
        def allblue_devices(self, transport, _predicate, _context, out, count):
            out[0], count[0] = item, 1
            return 0

        def allblue_device_ble_advertisement(self, device, out):
            assert device == item
            out.manufacturer_record_count = 2
            out.metadata.local_name = name
            out.metadata.has_tx_power_level = 1
            out.metadata.tx_power_level = -9
            return 0

        def allblue_device_ble_manufacturer_record(self, device, index, out):
            out.company_id = 42
            out.data = payload
            out.data_len = 2 if index == 0 else 0
            return 0

        def allblue_devices_free(self, _, count):
            payload[0] = 0

    monkeypatch.setattr(client, "native", Native)
    dev, = allblue.devices(allblue.Transport.BLE)
    assert dev.id == "opaque-id"
    assert dev.name == "printer"
    assert dev.detail.address is None
    assert dev.detail.local_name == "local"
    assert dev.detail.tx_power_dbm == -9
    assert dev.detail.manufacturer_data == b"ab"
    assert dev.detail.manufacturer_records == (allblue.BleManufacturerRecord(42, b"ab"),
                                              allblue.BleManufacturerRecord(42, b""))


@pytest.mark.skipif("ALLBLUE_FIXTURE_BLE_ID" not in os.environ, reason="requires private ble_sdk_fixture")
def test_targeted_admission_precedes_async_dispatch():
    async def consume():
        endpoint = allblue.BleEndpoint(os.environ["ALLBLUE_FIXTURE_BLE_ID"], profile=allblue.BleProfile.IVT_FF00)
        packets = Path(os.environ["ALLBLUE_FIXTURE_BLE_PACKETS"])
        before = len(packets.read_text().splitlines())
        async with await allblue.open_async(endpoint) as ch:
            # Neither coroutine has been handed to an executor yet.
            delayed = ch.write(b"old", characteristic_uuid="ff02", with_response=True)
            delayed_report = ch.write_report(b"old", characteristic_uuid="ff02", with_response=False)
            await ch.cancel_writes()
            with pytest.raises(allblue.ALLBlueCancelledError):
                await delayed
            stale = await delayed_report
            assert stale.outcome == allblue.WriteOutcome.CANCELLED and stale.unsubmitted_bytes == 3
            submitted = []
            for response in [True, False]:
                result = await ch.write_report(b"ok", characteristic_uuid="ff02", with_response=response,
                                               on_submitted=lambda: submitted.append(True))
                assert result.outcome == allblue.WriteOutcome.SUCCESS
                assert result.confirmation == (allblue.WriteConfirmation.PEER_ACKNOWLEDGED if response
                                               else allblue.WriteConfirmation.OS_ACCEPTED)
            assert submitted == [True]
        assert packets.read_text().splitlines()[before:] == [b"ok".hex()] * 2

    asyncio.run(asyncio.wait_for(consume(), 5))


@pytest.mark.parametrize("terminal", [ble.StatusCode.CANCELLED, ble.StatusCode.DISCONNECTED])
def test_terminal_ble_read_releases_handle_once(monkeypatch, terminal):
    calls = []

    class Library:
        def allblue_ble_observer_cancel(self, handle):
            calls.append("cancel")

        def allblue_ble_observer_free(self, handle):
            calls.append("free")

    def advance(handle, timeout, out):
        calls.append("next")
        return terminal

    monkeypatch.setattr(ble, "native", Library)
    observer = ble.BleObserver(ffi.cast("allblue_ble_observer_t *", 1), advance, "int32_t *", int)
    assert list(observer) == []
    assert list(observer) == []
    observer.close()
    assert calls == ["next", "cancel", "free"]
