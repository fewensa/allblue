#include <allblue/allblue.hpp>
#include "../examples/loopback_driver.h"
#include <cassert>
#include <future>
#include <cstdlib>
#include <thread>
#include <type_traits>
#ifdef ALLBLUE_ENABLE_HID
#include <allblue/allblue_hid.hpp>
#endif
#ifdef __linux__
#include <poll.h>
#include <pty.h>
#include <unistd.h>
#endif

using namespace allblue;
static_assert(std::is_same_v<ALLBlueChannel, Channel>);
using namespace std::chrono_literals;

template<class T> constexpr bool move_only =
    std::is_nothrow_move_constructible_v<T> && std::is_nothrow_move_assignable_v<T> &&
    !std::is_copy_constructible_v<T> && !std::is_copy_assignable_v<T>;
static_assert(move_only<Channel> && move_only<WatchSubscription> && move_only<DiscoverSubscription>);

static void flow_drain(Channel& ch, allblue_custom_sink_t* sink) {
    std::promise<void> entered, release, replacing;
    auto gate = release.get_future().share();
    auto owner = std::make_shared<int>(17);
    std::weak_ptr<int> lifetime = owner;
    ch.set_custom_flow({1, 16, [&, owner](const uint8_t*, size_t) {
        entered.set_value();
        gate.wait();
        assert(*owner == 17);
        return FlowDecision{1, 16};
    }});
    owner.reset();
    const uint8_t token = 1;
    std::thread parser([&] { allblue_custom_sink_push_flow_control(sink, &token, 1); });
    entered.get_future().wait();
    int called = 0;
    auto replacement = std::async(std::launch::async, [&] {
        replacing.set_value();
        ch.set_custom_flow({0, 8, [&](const uint8_t* p, size_t n) {
            assert(n == 1 && *p == 1);
            ++called;
            return FlowDecision{1, 8};
        }});
    });
    replacing.get_future().wait();
    assert(replacement.wait_for(25ms) == std::future_status::timeout && !lifetime.expired());
    release.set_value();
    parser.join();
    replacement.get();
    assert(lifetime.expired());
    allblue_custom_sink_push_flow_control(sink, &token, 1);
    ch.write(&token, 1, WriteMode::CustomFlow);
    assert(called == 1);
    ch.set_custom_flow(nullptr);
    allblue_custom_sink_push_flow_control(sink, &token, 1);
    assert(called == 1);
}

static void watch_drain(Channel& ch) {
    std::promise<void> entered, release, cancelling;
    auto gate = release.get_future().share();
    auto token = std::make_shared<int>(42);
    std::weak_ptr<int> lifetime = token;
    auto sub = ch.watch([&, token](auto, auto) {
        entered.set_value();
        gate.wait();
        assert(*token == 42);
    });
    token.reset();
    std::thread writer([&] { ch.write({42}); });
    entered.get_future().wait();
    auto cancelled = std::async(std::launch::async, [&] {
        cancelling.set_value();
        sub.cancel();
    });
    cancelling.get_future().wait();
    assert(cancelled.wait_for(25ms) == std::future_status::timeout && !lifetime.expired());
    release.set_value();
    writer.join();
    cancelled.get();
    assert(lifetime.expired());
}

static void loopback() {
    loopback_driver driver{};
    WatchSubscription survivor;
    {
        auto original = ALLBlue::open(CustomEndpoint(loopback_table(&driver)));
        Channel ch;
        ch = std::move(original);
        assert(ch.state() == ConnectionState::Connected && ch.max_packet_size() == 64);
        std::vector<uint8_t> watched;
        std::promise<void> bytes_done, packets_done;
        auto initial = ch.watch([&](auto p, auto n) {
            watched.insert(watched.end(), p, p + n);
            if (watched.size() == 8) bytes_done.set_value();
        });
        auto watch = std::move(initial);
        std::vector<std::vector<uint8_t>> packets;
        auto packet_watch = ch.watch_packets([&](auto p, auto n, auto service, auto characteristic) {
            assert(!service && !characteristic);
            packets.emplace_back(p, p + n);
            if (packets.size() == 2) packets_done.set_value();
        });
        auto states = ch.watch_state([](ConnectionState) { throw 1; });
        std::vector<uint8_t> packet{0, 1, 2, 0xff};
        ch.write(packet);
        ch.clear_read_buffer();
        ch.write(packet.data(), packet.size());
        assert(ch.read_exact(4, 500ms) == packet);
        assert(bytes_done.get_future().wait_for(2s) == std::future_status::ready);
        assert(packets_done.get_future().wait_for(2s) == std::future_status::ready);
        assert(watched == (std::vector<uint8_t>{0, 1, 2, 255, 0, 1, 2, 255}));
        assert((packets == std::vector<std::vector<uint8_t>>{packet, packet}));
        packet_watch.cancel();
        watch.cancel();

        WatchSubscription self;
        std::promise<bool> returned;
        self = ch.watch([&, token = std::make_shared<int>(42)](auto, auto) {
            self.cancel();
            returned.set_value(*token == 42);
            throw 1;
        });
        ch.write(packet);
        auto result = returned.get_future();
        assert(result.wait_for(2s) == std::future_status::ready && result.get() && watched.size() == 8);
        watch_drain(ch);
        flow_drain(ch, driver.sink);
        survivor = ch.watch([](auto, auto) {});
    }
    assert(driver.destroyed == 0);
    survivor.cancel();
    assert(driver.destroyed == 1);
    auto scan = ALLBlue::discover(Transport::All, [](const auto& dev) { (void)dev.to_endpoint(); });
    std::thread stop([subscription = std::move(scan)]() mutable { subscription.cancel(); });
    stop.join();
}

#ifdef __linux__
static void serial() {
    int master, slave;
    char path[128];
    assert(openpty(&master, &slave, path, nullptr, nullptr) == 0);
    auto ch = ALLBlue::open(SerialEndpoint(path, 9600));
    ::close(slave);
    const std::vector<uint8_t> tx{0, 0xff, 13, 10};
    ch.write(tx);
    std::vector<uint8_t> rx(tx.size());
    size_t pos = 0;
    while (pos < rx.size()) {
        pollfd available{master, POLLIN, 0};
        assert(poll(&available, 1, 2000) == 1);
        auto n = ::read(master, rx.data() + pos, rx.size() - pos);
        assert(n > 0);
        pos += static_cast<size_t>(n);
    }
    assert(rx == tx);
    assert(::write(master, tx.data(), tx.size()) == static_cast<ssize_t>(tx.size()));
    assert(ch.read_exact(tx.size(), 2s) == tx);
    ch.close();
    ::close(master);
}
#endif

#ifdef ALLBLUE_ENABLE_HID
struct HidEcho {
    allblue_hid_input_sink_t* sink{};
    uint8_t feature_id{}, feature{};
    int destroyed{};
    allblue_hid_custom_vtable_t table() {
        return {sizeof(allblue_hid_custom_vtable_t), this,
            [](void* p, allblue_hid_input_sink_t* s) { static_cast<HidEcho*>(p)->sink = s; },
            [](void* p, uint8_t id, const uint8_t* b, size_t n, size_t* sent) -> int32_t {
                *sent = n;
                return allblue_hid_input_sink_push(static_cast<HidEcho*>(p)->sink, id, b, n);
            },
            [](void* p, uint8_t id, const uint8_t* b, size_t n) -> int32_t {
                assert(n == 1);
                auto& d = *static_cast<HidEcho*>(p);
                d.feature_id = id;
                d.feature = b[0];
                return ALLBLUE_HID_OK;
            },
            [](void* p, uint8_t id, uint8_t* b, size_t cap, size_t* n) -> int32_t {
                auto& d = *static_cast<HidEcho*>(p);
                assert(cap && d.feature_id == id);
                b[0] = d.feature;
                *n = 1;
                return ALLBLUE_HID_OK;
            },
            [](void* p) {
                auto& d = *static_cast<HidEcho*>(p);
                allblue_hid_input_sink_free(d.sink);
                ++d.destroyed;
            }};
    }
};

static void hid_reports() {
    using namespace allblue::hid;
    static_assert(move_only<ALLBlueHidDevice> && move_only<HidReportSubscription>);
    HidEcho echo;
    {
        auto first = ALLBlueHidDevice::open_custom(echo.table());
        auto device = std::move(first);
        for (uint8_t id : {0, 2}) {
            std::vector<uint8_t> payload{0x42, 0, id};
            std::promise<void> watched;
            auto sub = device.watch_input_reports([&](uint8_t got, const uint8_t* p, size_t n) {
                assert(got == id && std::vector<uint8_t>(p, p + n) == payload);
                watched.set_value();
            });
            if (id == 0) {
                assert(device.write_output_report(id, payload) == payload.size());
            } else {
                device.cancel_writes();
                auto progress = device.write_output_report_tracked(id, payload, [] { assert(false); });
                assert(progress.outcome == allblue::WriteOutcome::Success && progress.confirmed_bytes == payload.size());
                assert(progress.confirmation == allblue::WriteConfirmation::DriverAccepted && !progress.observes_submission);
            }
            auto report = device.read_input_report(16, 2s);
            assert(report.first == id && report.second == payload);
            assert(watched.get_future().wait_for(2s) == std::future_status::ready);
            device.send_feature_report(id, {0xfe});
            assert(device.get_feature_report(id, 4) == std::vector<uint8_t>{0xfe});
        }
        device.close();
    }
    assert(echo.destroyed == 1);
}
#endif

#include "ble_fixture.hpp"

int main() {
    if (std::getenv("ALLBLUE_MFI_FIXTURE")) {
        {
            auto watch = classic::watch_accessories();
            auto attached = watch.next();
            assert(attached && attached->attached && attached->device.id == "73");
            auto cancelled = classic::show_accessory_picker_nothrow();
            assert(!cancelled.ok() && cancelled.error().status == Status::Cancelled);
            classic::show_accessory_picker();
            auto devices = ALLBlue::devices(Transport::Classic);
            assert(devices.size() == 1 && devices[0].id == attached->device.id);
            auto channel = ALLBlue::open(ClassicEndpoint::mfi(devices[0].id, "com.example.meter"));
            channel.write({0x41});
            assert(channel.read_exact(1, 1s) == std::vector<uint8_t>{0x41});
            channel.close();
            auto removed = watch.next();
            assert(removed && !removed->attached && removed->device.id == devices[0].id);
            watch.stop();
            assert(!watch.next(false));
        }
        auto another = classic::watch_accessories();
        assert(another.next()->attached);
        return 0;
    }
    test_ble_fixture();
    loopback();
#ifdef __linux__
    serial();
#endif
#ifdef ALLBLUE_ENABLE_HID
    hid_reports();
#endif
}
