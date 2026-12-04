#include "net_peer.h"
#include <allblue/allblue.h>

static void on_submitted(void *ctx) { ++*(int *)ctx; }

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
        allblue_open_retry_t retry = {sizeof(retry), 2, 10, 2000};
        allblue_open_control_t *control = NULL;
        assert(allblue_open_control_new(&retry, &control) == ALLBLUE_OK);
        uint32_t remaining = 0;
        assert(allblue_open_control_remaining(control, &remaining) == ALLBLUE_OK);
        assert(remaining > 0 && remaining <= retry.timeout_ms);
        assert(allblue_open_prepared_with_control(6, &ep, control, &channel) == ALLBLUE_OK);
        allblue_open_control_cancel(control);
        assert(allblue_open_control_remaining(control, &remaining) == ALLBLUE_ERR_CANCELLED);
        allblue_open_control_free(control);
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
    allblue_write_report_t report = {0};
    int submitted = 0;
    assert(allblue_channel_write_report_v2(channel, &request, 1, ALLBLUE_WRITE_DEFAULT, on_submitted, &submitted, &report) == ALLBLUE_ERR_INVALID_ARG);
    assert(submitted == 0);
    report.struct_size = sizeof(report);
    allblue_prepared_write_t *delayed = NULL;
    assert(allblue_channel_prepare_write(channel, &delayed) == ALLBLUE_OK);
    assert(allblue_channel_cancel_writes(channel) == ALLBLUE_OK);
    assert(allblue_prepared_write_report(delayed, &request, 1, ALLBLUE_WRITE_DEFAULT, on_submitted, &submitted, &report) == ALLBLUE_OK);
    assert(report.status == ALLBLUE_ERR_CANCELLED && report.outcome == ALLBLUE_WRITE_CANCELLED);
    assert(report.confirmed_bytes == 0 && report.unsubmitted_bytes == 1 && submitted == 0);
    assert(allblue_prepared_write_report(delayed, &request, 1, ALLBLUE_WRITE_DEFAULT, on_submitted, &submitted, &report) == ALLBLUE_ERR_INVALID_ARG);
    allblue_prepared_write_free(delayed);
    allblue_prepared_write_t *fresh = NULL;
    assert(allblue_channel_prepare_write(channel, &fresh) == ALLBLUE_OK);
    assert(allblue_prepared_write_report(fresh, &request, 1, ALLBLUE_WRITE_DEFAULT, on_submitted, &submitted, &report) == ALLBLUE_OK);
    allblue_prepared_write_free(fresh);
    assert(submitted == 1 && report.outcome == ALLBLUE_WRITE_SUCCESS && report.confirmation == ALLBLUE_WRITE_OS_ACCEPTED);
    assert(report.confirmed_bytes == 1 && report.submitted_unknown_bytes == 0 && report.unsubmitted_bytes == 0);
    assert(allblue_channel_cancel_writes(channel) == ALLBLUE_OK);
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
    allblue_tcp_endpoint_t tcp = {0};
    tcp.struct_size = sizeof(tcp);
    tcp.host = "127.0.0.1";
    tcp.port = 9100;
    tcp.wifi = &cfg;
    allblue_channel_t *ch = NULL;
    assert(allblue_open_tcp(&tcp, &ch) == ALLBLUE_ERR_CANCELLED && ch == NULL);
    allblue_udp_endpoint_t udp = {0};
    udp.struct_size = sizeof(udp);
    udp.remote_host = tcp.host;
    udp.remote_port = 9101;
    udp.wifi = &cfg;
    assert(allblue_open_udp(&udp, &ch) == ALLBLUE_ERR_CANCELLED && ch == NULL);
    allblue_network_binding_t explicit_bind = {0};
    udp.bind = &explicit_bind;
    assert(allblue_open_udp(&udp, &ch) == ALLBLUE_ERR_INVALID_ARG && ch == NULL);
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

    allblue_discovery_state_watcher_t *state = NULL;
    int32_t event = -1;
    assert(allblue_watch_discovery_state(ALLBLUE_TRANSPORT_ALL, &state) == ALLBLUE_OK);
    assert(allblue_discovery_state_next(state, 1, &event) == ALLBLUE_OK && event == 0);
    assert(allblue_discovery_state_next(state, 0, &event) == ALLBLUE_OK && event == -1);
    allblue_discovery_state_stop(state);
    assert(allblue_discovery_state_next(state, 1, &event) == ALLBLUE_OK && event == -1);
    allblue_discovery_state_free(state);
    assert(allblue_watch_discovery_state(-1, &state) == ALLBLUE_ERR_INVALID_ARG && state == NULL);
    peer_init();
    exchange(SOCK_STREAM);
    exchange(SOCK_DGRAM);
    peer_finish();
    return 0;
}
