#include "net_peer.h"
#include <allblue/allblue.hpp>
#include <future>
using namespace allblue;

static void exchange(int type) {
    uint16_t port;
    auto peer = peer_open(type, &port);
    auto channel = type == SOCK_STREAM ? ALLBlue::open_tcp_nothrow(TcpEndpoint("127.0.0.1", port))
                                       : ALLBlue::open_udp_nothrow(UdpEndpoint("127.0.0.1", port));
    assert(channel.ok());
    assert(channel.value().write_nothrow({'Q'}).ok());
    peer_reply(peer, type);
    auto reply = channel.value().read_exact_nothrow(1, std::chrono::seconds(3));
    assert(reply.ok() && reply.value() == std::vector<uint8_t>{'R'});
    peer_close(peer);
}

static void discover_candidate() {
    uint16_t port;
    auto peer = peer_open(SOCK_STREAM, &port);
    NetDiscoveryConfig config;
    config.bind.emplace().local_ip = "127.0.0.1";
    config.tcp_candidates.emplace_back("127.0.0.1", port);
    std::promise<NetDetail> found;
    auto result = found.get_future();
    auto subscription = ALLBlue::discover_net_nothrow(config, [&](const NetDetail& detail) {
        found.set_value(detail);
    });
    assert(subscription.ok());
    assert(result.wait_for(std::chrono::seconds(3)) == std::future_status::ready);
    subscription.value().cancel();
    auto detail = result.get();
    assert(detail.protocol == NetProtocol::Tcp && detail.host == "127.0.0.1" && detail.port == port);
    assert(detail.bind.interface_index != 0);
    peer_close(peer);
}

int main() {
    peer_init();
    exchange(SOCK_STREAM);
    exchange(SOCK_DGRAM);
    discover_candidate();
    peer_finish();
}
