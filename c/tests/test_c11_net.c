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
    allblue_net_info_t info;
    if (type == SOCK_STREAM) {
        assert(allblue_channel_net_info(channel, &info) == ALLBLUE_OK);
        assert(strcmp(info.local_ip, "127.0.0.1") == 0 && info.local_port != 0);
        assert(strcmp(info.remote_ip, "127.0.0.1") == 0 && info.remote_port == port);
    } else {
        assert(allblue_channel_net_info(channel, &info) == ALLBLUE_ERR_UNSUPPORTED);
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
    allblue_wifi_config_t cfg = {0};
    cfg.struct_size = sizeof(cfg);
    cfg.ssid = "local";
    allblue_wifi_session_t *session = NULL;
    allblue_wifi_cancellation_t *token = allblue_wifi_cancellation_new();
    assert(token != NULL);
    allblue_wifi_cancel(token);
    cfg.cancellation = token;
    assert(allblue_wifi_connect(&cfg, NULL, NULL, &session) == ALLBLUE_ERR_CANCELLED);
    assert(session == NULL);
    allblue_wifi_cancellation_free(token);
    cfg.cancellation = NULL;
    cfg.security = ALLBLUE_WIFI_SECURITY_UNSUPPORTED;
    assert(allblue_wifi_connect(&cfg, NULL, NULL, &session) == ALLBLUE_ERR_UNSUPPORTED);
#ifndef __ANDROID__
    allblue_network_binding_t network = {0};
    allblue_process_network_lease_t *lease = NULL;
    assert(allblue_process_network_acquire(&network, &lease) == ALLBLUE_ERR_UNSUPPORTED);
    assert(lease == NULL);
    assert(allblue_process_network_release(lease) == ALLBLUE_OK);
#endif
    peer_init();
    exchange(SOCK_STREAM);
    exchange(SOCK_DGRAM);
    peer_finish();
    return 0;
}
