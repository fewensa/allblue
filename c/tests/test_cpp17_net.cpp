#include "net_peer.h"
#include <allblue/allblue.hpp>
#include "net_interfaces_fixture.hpp"
#include "net_fallback_fixture.hpp"
#include <future>
using namespace allblue;

static Result<Channel> open_access_peer(int type, uint16_t port) {
    Endpoint endpoint = type == SOCK_STREAM ? Endpoint(TcpEndpoint("127.0.0.1", port))
                                             : Endpoint(UdpEndpoint("127.0.0.1", port));
    auto request = AccessRequest::open(endpoint);
    auto observed = ALLBlue::access_status_nothrow(request);
    assert(observed.ok() && observed.value().status == AccessStatus::Ready);
    OpenOptions options;
    options.retry = OpenRetry{2, std::chrono::milliseconds(1), std::chrono::seconds(2)};
    if (type == SOCK_STREAM) {
        auto prepared = ALLBlue::request_access_nothrow(request);
        assert(prepared.ok() && prepared.value().endpoint());
        auto selected = prepared.value().endpoint();
        prepared = AccessResult{};
        return ALLBlue::open_nothrow(selected, options);
    }
    options.interactive = true;
    return ALLBlue::open_nothrow(endpoint, options);
}

static void cancelled_access() {
    auto control = OpenControl::create_nothrow();
    assert(control.ok());
    control.value().cancel();
    auto request = AccessRequest::open(TcpEndpoint("127.0.0.1", 1));
    auto result = ALLBlue::request_access_nothrow(request, &control.value());
    assert(result.ok() && result.value().status == AccessStatus::Cancelled && !result.value().endpoint());
    assert(!ALLBlue::open_nothrow(result.value().endpoint()).ok());
#ifdef ALLBLUE_HAS_EXCEPTIONS
    assert(ALLBlue::access_status(request, &control.value()).status == AccessStatus::Cancelled);
#endif
}

static void exchange(int type) {
    uint16_t port;
    auto peer = peer_open(type, &port);
    auto channel = open_access_peer(type, port);
    assert(channel.ok());
    auto info = channel.value().net_info_nothrow();
    if (type == SOCK_STREAM) {
        assert(info.ok() && info.value().local_port != 0);
        assert(std::string(info.value().remote_ip) == "127.0.0.1" && info.value().remote_port == port);
#ifdef ALLBLUE_HAS_EXCEPTIONS
        assert(channel.value().net_info().local_port == info.value().local_port);
#endif
    } else {
        assert(!info.ok());
    }
    assert(!channel.value().disconnect_reason_nothrow().value());
    std::promise<std::optional<DisconnectReason>> terminal;
    auto disconnected = terminal.get_future();
    auto states = channel.value().watch_state_nothrow([&](ConnectionState state) {
        if (state == ConnectionState::Disconnected)
            terminal.set_value(channel.value().disconnect_reason_nothrow().value());
    });
    assert(states.ok());
    std::promise<uint16_t> sender;
    auto observed = sender.get_future();
    auto subscription = channel.value().watch_packet_details_nothrow([&](const allblue_packet_detail_t& packet) {
        assert(packet.kind == ALLBLUE_PACKET_DATA && packet.length == 1 && packet.data[0] == 'R');
        if (type == SOCK_DGRAM) {
            assert(packet.remote_ip && std::string(packet.remote_ip) == "127.0.0.1");
            assert(packet.source && std::string(packet.source) == "127.0.0.1:" + std::to_string(port));
        }
        sender.set_value(packet.remote_port);
    });
    assert(subscription.ok());
    size_t submitted = 0;
    auto sent = channel.value().write_report_nothrow({'Q'}, [&] { ++submitted; });
    assert(sent.ok() && sent.value().outcome == WriteOutcome::Success && submitted == 1);
    assert(sent.value().observes_submission && sent.value().confirmation == WriteConfirmation::OsAccepted);
    assert(sent.value().confirmed_bytes == 1 && sent.value().submitted_unknown_bytes == 0 && sent.value().unsubmitted_bytes == 0);
    assert(channel.value().cancel_writes_nothrow().ok());
    peer_reply(peer, type);
    auto reply = channel.value().read_exact_nothrow(1, std::chrono::seconds(3));
    assert(reply.ok() && reply.value() == std::vector<uint8_t>{'R'});
    assert(observed.wait_for(std::chrono::seconds(3)) == std::future_status::ready);
    assert(observed.get() == (type == SOCK_DGRAM ? port : 0));
    const auto expected = type == SOCK_STREAM ? DisconnectKind::PeerClosed : DisconnectKind::LocalClose;
    if (type == SOCK_DGRAM) assert(channel.value().close_nothrow().ok());
    assert(disconnected.wait_for(std::chrono::seconds(3)) == std::future_status::ready);
    assert(disconnected.get()->kind == expected);
    assert(channel.value().close_nothrow().ok());
    assert(channel.value().disconnect_reason_nothrow().value()->kind == expected);
    peer_close(peer);
}

static void discover_candidate() {
    uint16_t port;
    auto peer = peer_open(SOCK_STREAM, &port);
    NetDiscoveryConfig config;
    config.bind.emplace().local_ip = "127.0.0.1";
    config.tcp_candidates.emplace_back("127.0.0.1", port);
    auto activity = ALLBlue::watch_discovery_state_nothrow(Transport::Net);
    assert(activity.ok());
    assert(activity.value().next_nothrow().value() == false);
    std::promise<NetDetail> found;
    auto result = found.get_future();
    auto subscription = ALLBlue::discover_net_nothrow(config, [&](const NetDetail& detail) {
        found.set_value(detail);
    });
    assert(subscription.ok());
    assert(result.wait_for(std::chrono::seconds(3)) == std::future_status::ready);
    assert(activity.value().next_nothrow().value() == true);
    assert(activity.value().next_nothrow().value() == false);
    assert(!ALLBlue::is_discovering_nothrow(Transport::Net).value());
    activity.value().stop();
    assert(!activity.value().next_nothrow().value().has_value());
    subscription.value().cancel();
    auto detail = result.get();
    assert(detail.protocol == NetProtocol::Tcp && detail.host == "127.0.0.1" && detail.port == port);
    assert(detail.bind.interface_index != 0);
    peer_close(peer);
}

int main() {
#if !defined(__APPLE__) && !defined(__ANDROID__)
    auto lan = AccessRequest::local_network();
    assert(ALLBlue::access_status(lan).status == AccessStatus::Unsupported);
    assert(ALLBlue::request_access(lan).status == AccessStatus::Unsupported);
#endif
    WifiHotspotConfig wifi{};
    wifi.ssid = "printer";
    wifi.security = WifiSecurity::Unsupported;
    TcpEndpoint tcp_wifi("127.0.0.1", 9100);
    tcp_wifi.wifi = wifi;
    const auto unsupported = ALLBlue::open_nothrow(tcp_wifi);
    assert(!unsupported.ok() && unsupported.error().status == Status::Unsupported);
    UdpEndpoint udp_wifi("127.0.0.1", 9101);
    udp_wifi.wifi = wifi;
    udp_wifi.bind.local_ip = "127.0.0.1";
    const auto conflict = ALLBlue::open_nothrow(udp_wifi);
    assert(!conflict.ok() && conflict.error().status == Status::InvalidArg);

#ifndef __ANDROID__
    auto process = ProcessNetworkBinding::acquire_nothrow(NetworkBinding{});
    assert(!process.ok() && process.error().status == Status::Unsupported);
    WifiHotspotConfig station;
    station.ssid = "Station";
    auto joined = ProcessNetworkBinding::acquire_nothrow(station, true);
    assert(!joined.ok() && joined.error().status == Status::Unsupported);
#endif
    cancelled_access();
    peer_init();
    virtual_network_fixture();
    deferred_probe_fixture();
    filtered_probe_fixture();
    auto interfaces = ALLBlueNet::interfaces_nothrow();
    assert(interfaces.ok() && !interfaces.value().empty());
    exchange(SOCK_STREAM);
    exchange(SOCK_DGRAM);
    discover_candidate();
    peer_finish();
}
