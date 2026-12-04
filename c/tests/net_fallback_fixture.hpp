#pragma once

#include <future>
#include <chrono>

static bool probe_ready(peer_fd fd, long milliseconds) {
    fd_set input;
    FD_ZERO(&input);
    FD_SET(fd, &input);
    timeval timeout{milliseconds / 1000, (milliseconds % 1000) * 1000};
    int count = select(static_cast<int>(fd + 1), &input, nullptr, nullptr, &timeout);
    assert(count >= 0);
    return count == 1;
}

// A foreign event loop may evaluate its predicate after the native callback returns.
static void deferred_probe_fixture() {
    using namespace std::chrono_literals;
    struct Events { std::promise<char> first, second; std::promise<int> finished; } events;
    uint16_t port;
    peer_fd peer = peer_open(SOCK_DGRAM, &port);
    const uint8_t query = 'Q';
    allblue_udp_probe_t probe{5, "127.0.0.1/32", port, 0, 100, &query, 1};
    allblue_udp_schedule_t schedule{0, 1};
    allblue_network_binding_t link{};
    link.local_ip = "127.0.0.1";
    allblue_net_discovery_options_t opts{};
    opts.struct_size = sizeof(opts);
    opts.bind = &link;
    opts.udp_probes = &probe;
    opts.udp_probe_count = 1;
    opts.udp_schedules = &schedule;
    opts.stop_udp_on_first_match = opts.defer_udp_match = 1;
    opts.on_finished = [](int status, const char*, void* ctx) {
        static_cast<Events*>(ctx)->finished.set_value(status);
    };
    auto notify = [](const allblue_net_detail_t* detail, void* ctx) {
        assert(detail->raw_probe_length == 1);
        auto& e = *static_cast<Events*>(ctx);
        const char byte = static_cast<char>(detail->raw_probe_response[0]);
        (byte == 'X' ? e.first : e.second).set_value(byte);
    };
    auto first = events.first.get_future(), second = events.second.get_future();
    auto finished = events.finished.get_future();
    allblue_discoverer_t* scan = nullptr;
    assert(allblue_discover_net(&opts, notify, &events, &scan) == ALLBLUE_OK);
    assert(probe_ready(peer, 2000));
    sockaddr_in from{};
    peer_len size = sizeof(from);
    char request = 0;
    assert(recvfrom(peer, &request, 1, 0, reinterpret_cast<sockaddr*>(&from), &size) == 1 && request == 'Q');
    assert(sendto(peer, "X", 1, 0, reinterpret_cast<sockaddr*>(&from), size) == 1);
    assert(first.wait_for(2s) == std::future_status::ready && first.get() == 'X');
    assert(sendto(peer, "R", 1, 0, reinterpret_cast<sockaddr*>(&from), size) == 1);
    assert(second.wait_for(2s) == std::future_status::ready && second.get() == 'R');
    assert(finished.wait_for(0ms) == std::future_status::timeout);
    assert(allblue_net_accept_udp(scan) == ALLBLUE_OK);
    assert(finished.wait_for(2s) == std::future_status::ready && finished.get() == ALLBLUE_OK);
    allblue_discover_stop(scan);
    peer_close(peer);
}

static void filtered_probe_fixture() {
    using namespace allblue;
    using namespace std::chrono_literals;
    uint16_t first_port, next_port, late_port;
    auto first = peer_open(SOCK_DGRAM, &first_port);
    auto next = peer_open(SOCK_DGRAM, &next_port);
    auto late = peer_open(SOCK_DGRAM, &late_port);
    NetDiscoveryConfig cfg;
    cfg.bind.emplace().local_ip = "127.0.0.1";
    cfg.stop_udp_on_first_match = true;
    cfg.interactive = true;
    cfg.udp_probes = {
        {UdpProbeTarget::Unicast, "127.0.0.1", first_port, {'Q'}, 3s},
        {UdpProbeTarget::HostSweep, "127.0.0.1/32", next_port, {'Q'}, 100ms, 0, 100ms, 1},
        {UdpProbeTarget::Unicast, "127.0.0.1", late_port, {'Q'}, 3s, 0, 700ms}
    };
    std::promise<void> done;
    auto completed = done.get_future();
    auto on_device = [&](const NetDetail& d) { assert(d.port == next_port); };
    auto accept = [&](const NetDetail& d) {
        return d.port == next_port && d.raw_probe_response == std::vector<uint8_t>{'R'};
    };
    auto finished = [&](Result<void> result) { assert(result.ok()); done.set_value(); };
#ifdef ALLBLUE_HAS_EXCEPTIONS
    auto sub = ALLBlue::discover_net(cfg, on_device, accept, finished);
#else
    auto result = ALLBlue::discover_net_nothrow(cfg, on_device, accept, finished);
    assert(result.ok());
    auto sub = std::move(result).value();
#endif
    assert(probe_ready(first, 2000));
    peer_reply(first, SOCK_DGRAM);
    assert(probe_ready(next, 2000));
    peer_reply(next, SOCK_DGRAM);
    assert(completed.wait_for(2s) == std::future_status::ready);
    assert(!probe_ready(late, 750));
    sub.cancel();
    for (auto fd : {first, next, late}) peer_close(fd);
}
