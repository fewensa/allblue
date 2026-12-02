#include "net_peer.h"
#include <allblue/allblue.h>

static void exchange(int type) {
    uint16_t port;
    peer_fd peer = peer_open(type, &port);
    allblue_channel_t *channel = NULL;
    if (type == SOCK_STREAM) {
        allblue_tcp_endpoint_t ep = {0};
        ep.struct_size = sizeof(ep);
        ep.host = "127.0.0.1";
        ep.port = port;
        assert(allblue_open_tcp(&ep, &channel) == ALLBLUE_OK);
    } else {
        allblue_udp_endpoint_t ep = {0};
        ep.struct_size = sizeof(ep);
        ep.remote_host = "127.0.0.1";
        ep.remote_port = port;
        assert(allblue_open_udp(&ep, &channel) == ALLBLUE_OK);
    }
    const uint8_t request = 'Q';
    uint8_t reply = 0;
    assert(allblue_channel_write(channel, &request, 1, ALLBLUE_WRITE_DEFAULT) == ALLBLUE_OK);
    peer_reply(peer, type);
    assert(allblue_channel_read_exact(channel, &reply, 1, 3000) == ALLBLUE_OK && reply == 'R');
    allblue_channel_free(channel);
    peer_close(peer);
}

int main(void) {
    peer_init();
    exchange(SOCK_STREAM);
    exchange(SOCK_DGRAM);
    peer_finish();
    return 0;
}
