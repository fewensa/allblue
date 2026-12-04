#pragma once

#if defined(__linux__) && !defined(__ANDROID__)
#include <linux/if_packet.h>
#include <net/ethernet.h>
#include <net/if.h>
#include <poll.h>
#include <cstdlib>
#include <cstring>

static int capture_on(const char* name) {
    const int fd = socket(AF_PACKET, SOCK_DGRAM, htons(ETH_P_IP));
    assert(fd >= 0);
    sockaddr_ll addr{};
    addr.sll_family = AF_PACKET;
    addr.sll_ifindex = static_cast<int>(if_nametoindex(name));
    addr.sll_protocol = htons(ETH_P_IP);
    assert(addr.sll_ifindex > 0 && bind(fd, reinterpret_cast<sockaddr*>(&addr), sizeof(addr)) == 0);
    return fd;
}

// In an isolated namespace: one veth pair (abnet, abpeer), a second (abother,
// abunused), and two addresses on abnet. Capture on the opposite ends so only
// packets that actually crossed the selected link satisfy the assertions.
static void virtual_network_fixture() {
    if (!std::getenv("ALLBLUE_TEST_VETH")) return;
    auto links = allblue::ALLBlueNet::interfaces_nothrow();
    assert(links.ok());
    allblue::NetDiscoveryConfig cfg;
    size_t addresses = 0;
    for (const auto& link : links.value()) {
        if (link.bind.interface_name != "abnet") continue;
        ++addresses;
        assert(link.prefix_len == 24 && link.kind == allblue::InterfaceKind::Ethernet);
        if (link.bind.local_ip == "192.0.2.2") cfg.bind = link.bind;
    }
    assert(addresses == 2 && cfg.bind);
    pollfd sockets[] = {{capture_on("abpeer"), POLLIN, 0}, {capture_on("abunused"), POLLIN, 0}};
    cfg.udp_probes.push_back({allblue::UdpProbeTarget::DirectedBroadcast, "192.0.2.0/24", 42420, {'F'}});
    auto sub = allblue::ALLBlue::discover_net_nothrow(cfg, [](const allblue::NetDetail&) {});
    assert(sub.ok() && poll(sockets, 2, 2000) == 1 && sockets[0].revents == POLLIN && sockets[1].revents == 0);
    uint8_t bytes[128];
    const auto n = recv(sockets[0].fd, bytes, sizeof(bytes), 0);
    assert(n >= 29 && bytes[9] == IPPROTO_UDP);
    const uint8_t source[] = {192, 0, 2, 2}, destination[] = {192, 0, 2, 255};
    assert(std::memcmp(bytes + 12, source, 4) == 0 && std::memcmp(bytes + 16, destination, 4) == 0);
    const size_t hlen = (bytes[0] & 15u) * 4u;
    assert(static_cast<size_t>(n) >= hlen + 9 && bytes[hlen + 8] == 'F');
    sub.value().cancel();
    close(sockets[0].fd);
    close(sockets[1].fd);
}
#else
static void virtual_network_fixture() {}
#endif
