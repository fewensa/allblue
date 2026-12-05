#include <allblue/allblue.hpp>
#include <allblue/allblue_hid.hpp>
#include <cassert>
#include <condition_variable>
#include <cstdlib>
#include <mutex>
#include <numeric>

using namespace allblue;
using namespace std::chrono_literals;
extern "C" void c11_serial(void);
extern "C" void c11_classic(void);

static unsigned id(const char* key) { return std::stoul(std::getenv(key)); }

static ClassicEndpoint classic_endpoint() {
    ClassicEndpoint endpoint(std::getenv("VHIL_SPP_ADDR"));
    endpoint.secure(false);
    if (std::getenv("VHIL_RFCOMM_CHANNEL")) endpoint.rfcomm_channel(id("VHIL_RFCOMM_CHANNEL"));
    return endpoint;
}

static void bus(const std::string& kind) {
    if (kind == "hid") {
        auto devices = hid::ALLBlueHidDevice::devices([](const auto& d) {
            return d.vid == id("VHIL_HID_VID") && d.pid == id("VHIL_HID_PID");
        });
        assert(devices.size() == 1);
        auto dev = hid::ALLBlueHidDevice::open(devices.at(0));
        std::vector<uint8_t> data(64, 0x53);
        assert(dev.write_output_report(0, data) == data.size());
        auto reply = dev.read_input_report(64, 5s);
        assert(reply.first == 0 && reply.second == data);
        return;
    }
    auto ch = kind == "ble" ? ALLBlue::open(BleEndpoint(std::getenv("VHIL_BLE_ADDR"))) :
        kind == "spp" ? ALLBlue::open(classic_endpoint()) :
        ALLBlue::open(UsbEndpoint(id("VHIL_USB_VID"), id("VHIL_USB_PID")));
    const std::vector<uint8_t> data{0, 83, 255};
    ch.write(data.data(), data.size(), kind == "ble" ? WriteMode::IvtFf03 : WriteMode::Default);
    assert(ch.read_exact(3, 5s) == data);
}

int main(int argc, char**) {
    const std::string kind = std::getenv("VHIL_CASE");
    if (argc > 1 && kind == "spp") { c11_classic(); return 0; }
    if (kind != "serial") { bus(kind); return 0; }
    if (argc > 1) { c11_serial(); return 0; }
    assert(static_cast<int>(WriteMode::CustomFlow) == 1000);
    auto reject = [](const ALLBlueDevice& d) { (void)d.to_endpoint(); return false; };
    assert(ALLBlue::devices(Transport::Serial, reject).empty());
    auto scan = ALLBlue::discover(Transport::Serial, [](const auto&) { std::abort(); }, reject);
    assert(hid::ALLBlueHidDevice::devices([](const auto&) { return false; }).empty());
    auto ch = ALLBlue::open(SerialEndpoint(std::getenv("VHIL_PTY_PATH"), 115200));
    assert(ch.state() == ConnectionState::Connected && ch.max_packet_size() > 0);
    std::mutex mutex;
    std::condition_variable arrived;
    std::vector<uint8_t> watched;
    auto states = ch.watch_state([](ConnectionState) {});
    auto sub = ch.watch([&](auto bytes, auto size) {
        std::lock_guard<std::mutex> guard(mutex);
        watched.insert(watched.end(), bytes, bytes + size);
        arrived.notify_one();
    });
    auto expect = [&](const std::vector<uint8_t>& expected) {
        std::unique_lock<std::mutex> lock(mutex);
        assert(arrived.wait_for(lock, 5s, [&] { return watched.size() >= expected.size(); }));
        assert(watched == expected);
        watched.clear();
    };
    ch.write({0xa5});
    expect({0xa5});
    ch.clear_read_buffer();
    assert(ch.try_read(1).empty());
    ch.set_custom_flow({256, 64, [](auto, auto) { return FlowDecision{}; }});
    std::vector<uint8_t> frame(256);
    std::iota(frame.begin(), frame.end(), 0);
    ch.write(frame.data(), frame.size(), WriteMode::CustomFlow);
    assert(ch.read(1, 5s) == std::vector<uint8_t>{0});
    assert(ch.read_exact(255, 5s) == std::vector<uint8_t>(frame.begin() + 1, frame.end()));
    expect(frame);
    ch.close();
}
