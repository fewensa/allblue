#include "net_peer.h"
#include <allblue/allblue.hpp>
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

int main() {
    peer_init();
    exchange(SOCK_STREAM);
    exchange(SOCK_DGRAM);
    peer_finish();
}
