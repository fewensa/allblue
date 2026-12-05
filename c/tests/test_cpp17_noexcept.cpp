#include <allblue/allblue.hpp>
#include "../examples/loopback_driver.h"
#include <cassert>
#ifdef ALLBLUE_ENABLE_HID
#include <allblue/allblue_hid.hpp>
#endif

using namespace allblue;
using namespace std::chrono_literals;

#include "ble_fixture.hpp"

int main() {
    const auto available = supported_transports();
    assert(supports_transport(Transport::All) == !available.empty());
    assert(!supports_transport(static_cast<Transport>(-1)));
    for (auto kind : available) {
        assert(kind != Transport::All && ALLBlue::supports_transport(kind));
    }
    auto invalid_picker = classic::show_accessory_picker_nothrow(0ms);
    assert(!invalid_picker.ok() && invalid_picker.error().status == Status::InvalidArg);
#if !defined(__APPLE__)
    auto accessories = classic::watch_accessories_nothrow();
    assert(!accessories.ok() && accessories.error().status == Status::Unsupported);
#endif
    test_ble_fixture();
    auto control = allblue::OpenControl::create_nothrow(allblue::OpenRetry{2, 20ms, 1s});
    assert(control.ok());
    assert(control.value().remaining_ms_nothrow().ok());
    control.value().cancel();
    assert(!control.value().remaining_ms_nothrow().ok());
    auto list = ALLBlue::devices_nothrow(Transport::All, [](const auto& dev) { return !dev.id.empty(); });
    assert(list.ok());
    for (const auto& d : list.value()) (void)d.to_endpoint();
    auto scan = ALLBlue::discover_nothrow(Transport::All, [](const auto&) {});
    assert(scan.ok());
    scan.value().cancel();
    auto invalid = ALLBlue::open_nothrow(SerialEndpoint("", 0).data_bits(9));
    assert(!invalid.ok() && invalid.error().status == Status::InvalidArg && !invalid.error().message.empty());

    loopback_driver external{};
    {
        auto opened = ALLBlue::open_nothrow(CustomEndpoint(external_table(&external, ALLBLUE_DRIVER_STREAM)));
        assert(opened.ok());
        auto report = opened.value().write_report_nothrow({0x41});
        assert(report.ok() && report.value().confirmed_bytes == 1);
        assert(opened.value().read_exact_nothrow(1, 2s).value() == std::vector<uint8_t>{0x41});
    }
    assert(external.detached == 1 && external.closed == 0 && external.destroyed == 1);
    loopback_driver driver{};
    auto opened = ALLBlue::open_nothrow(CustomEndpoint(loopback_table(&driver)));
    assert(opened.ok());
    auto ch = std::move(opened).value();
    assert(ch.state_nothrow().value() == ConnectionState::Connected && ch.max_packet_size_nothrow().value() == 64);
    auto watch = ch.watch_nothrow([](auto, auto) {});
    auto states = ch.watch_state_nothrow([](ConnectionState) {});
    assert(watch.ok() && states.ok());
    const std::vector<uint8_t> tx{1, 2};
    uint8_t bytes[2]{};
    assert(ch.write_nothrow(tx).ok());
    assert(ch.read_nothrow(bytes, 2).value() == 2 && bytes[0] == 1);
    assert(ch.write_nothrow(tx.data(), 2).ok());
    assert(ch.read_nothrow(2).value() == tx);
    assert(ch.write_nothrow(tx).ok() && ch.read_exact_nothrow(bytes, 2, 1s).ok());
    assert(ch.write_nothrow(tx).ok() && ch.read_exact_nothrow(2, 1s).value() == tx);
    assert(ch.try_read_nothrow(bytes, 2).value() == 0 && ch.try_read_nothrow(2).value().empty());
    assert(ch.clear_read_buffer_nothrow().ok());
    auto timeout = ch.read_exact_nothrow(1, 5ms);
    assert(!timeout.ok() && timeout.error().status == Status::Timeout);
    assert(ch.set_custom_flow_nothrow({2, 4, [](auto, auto) { return FlowDecision{}; }}).ok());
    assert(ch.write_nothrow(tx, WriteMode::CustomFlow).ok());
    assert(ch.set_custom_flow_nothrow(nullptr).ok());
    assert(ch.close_nothrow().ok());

#ifdef ALLBLUE_ENABLE_HID
    using namespace allblue::hid;
    auto activity = ALLBlueHidDevice::watch_discovery_state_nothrow();
    assert(activity.ok());
    assert(activity.value().next_nothrow(false).value() == false);
    assert(ALLBlueHidDevice::devices_nothrow().ok());
    auto discovery = ALLBlueHidDevice::discover_nothrow([](const auto&) {});
    assert(discovery.ok());
    assert(ALLBlueHidDevice::is_discovering_nothrow().value());
    assert(activity.value().next_nothrow(false).value() == true);
    discovery.value().cancel();
    assert(activity.value().next_nothrow().value() == false);
    activity.value().stop();
    ALLBlueHidInfo missing{};
    assert(!ALLBlueHidDevice::open_nothrow(missing).ok());
    auto hid_control = HidOpenControl::create_nothrow(OpenRetry{2, std::chrono::milliseconds(1), std::chrono::seconds(2)});
    assert(hid_control.ok() && hid_control.value().remaining_ms_nothrow().value() > 0);
    hid_control.value().cancel();
    assert(ALLBlueHidDevice::open_nothrow(missing, hid_control.value()).error().status == Status::Cancelled);
    assert(!ALLBlueHidDevice::open_custom_nothrow({}).ok());
    ALLBlueHidDevice empty;
    assert(!empty.cancel_writes_nothrow().ok());
    assert(!empty.write_output_report_tracked_nothrow(0, tx).ok());
    assert(!empty.write_output_report_nothrow(0, tx).ok());
    assert(!empty.write_output_report_nothrow(0, bytes, 2).ok());
    assert(!empty.read_input_report_nothrow(2, 1ms).ok());
    assert(!empty.read_input_report_nothrow(bytes, 2, 1ms).ok());
    assert(!empty.send_feature_report_nothrow(0, tx).ok());
    assert(!empty.send_feature_report_nothrow(0, bytes, 2).ok());
    assert(!empty.get_feature_report_nothrow(0, 2).ok());
    assert(!empty.get_feature_report_nothrow(0, bytes, 2).ok());
    assert(!empty.watch_input_reports_nothrow([](auto, auto, auto) {}).ok());
    assert(!empty.clear_read_buffer_nothrow().ok() && empty.close_nothrow().ok());
#endif
}
