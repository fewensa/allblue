#pragma once
#include <allblue/allblue.hpp>
#include <cassert>
#include <cstdlib>

inline void test_ble_fixture() {
    using namespace allblue;
    using namespace std::chrono_literals;
    allblue_device_t raw{};
    raw.transport = ALLBLUE_TRANSPORT_SERIAL;
    raw.id = "/dev/example";
    raw.path = raw.id;
    raw.name = "Printer\0padding";
    raw.serial_number = "Serial\0\0";
    const auto decoded = detail::device_from_native(raw);
    assert(decoded.id == raw.id && decoded.name == "Printer");
    const auto& serial = std::get<SerialDetail>(decoded.detail);
    assert(serial.path == raw.path && serial.serial_number == "Serial");

    if (!std::getenv("ALLBLUE_FIXTURE_BLE_ID")) return;
    auto state = ble::adapter_state_nothrow();
    assert(state.ok() && state.value() == BleAdapterState::On);
    auto changes = ble::watch_adapter_state_nothrow();
    assert(changes.ok() && changes.value().next_nothrow(2s).value() == state.value());
    changes.value().cancel();
    assert(changes.value().next_nothrow(2s).error().status == Status::Cancelled);
    auto devices = ALLBlue::devices_nothrow(Transport::Ble);
    assert(devices.ok() && devices.value().size() == 1);
    auto& d = devices.value().front();
    auto& ad = std::get<BleDetail>(d.detail);
    assert(ad.address == d.id && ad.local_name == "Broadcast name" && ad.tx_power_dbm == -12);
    assert(ad.manufacturer_records.size() == 1 && ad.manufacturer_records[0].company_id == 42);
    assert(ad.manufacturer_records[0].data == (std::vector<uint8_t>{1,2,3}));
    assert(ad.service_data.at("180f") == (std::vector<uint8_t>{0,100}));

    auto ep = std::get<BleEndpoint>(d.to_endpoint());
    ep.profile_candidates({{BleUuidMatch::prefix("0000ff00"), BleUuidMatch::pattern("0000ff02-*")}})
        .inter_chunk_delay(8ms).override_chunk_size(2).preferred_mtu(247);
    auto ch = ALLBlue::open_nothrow(ep);
    assert(ch.ok());
    auto b = ch.value().ble();
    assert(b);
    auto info = b->profile_info_nothrow();
    assert(info.ok() && !info.value().write_with_response && info.value().write_uuid.find("0000ff02-") == 0);
    assert(b->mtu_nothrow().value().effective_payload == 2);
    auto limits = b->watch_mtu_nothrow();
    assert(limits.ok() && limits.value().next_nothrow(2s).value().effective_payload == 2);
    auto bytes = b->read_characteristic_nothrow("ff04", "ff00", 1s);
    assert(bytes.ok() && bytes.value() == (std::vector<uint8_t>{1,2,3}));
    assert(ch.value().write_nothrow({0,1,2,3,4}).ok());
    assert(ch.value().close_nothrow().ok());
#ifdef ALLBLUE_HAS_EXCEPTIONS
    auto raii = ALLBlue::open(ep);
    assert(ble::adapter_state() == BleAdapterState::On);
    assert(ble::watch_adapter_state().next(1s) == BleAdapterState::On);
    assert(raii.ble()->profile_info().service_uuid.find("0000ff00-") == 0);
    assert(raii.ble()->read_characteristic("ff04", {}, 1s) == (std::vector<uint8_t>{1,2,3}));
    assert(raii.ble()->watch_mtu().next(1s).effective_payload == 2);
#endif
}
