#include "sdk.h"
#include <stdio.h>
#include <string.h>
#include <stdlib.h>

int sdk_net_transport(void) { return ALLBLUE_TRANSPORT_NET; }
struct Sdk {
    allblue_channel_t *ch;
    allblue_hid_device_t *hid;
    allblue_discoverer_t *scan;
    uint64_t watch[8], state, reports;
};
Sdk *sdk_new(void) { return calloc(1, sizeof(Sdk)); }
void sdk_free(Sdk *s) {
    if (s->scan) allblue_discover_stop(s->scan);
    if (s->ch) {
        allblue_channel_close(s->ch);
        allblue_channel_free(s->ch);
    }
    if (s->hid) {
        allblue_hid_close(s->hid);
        allblue_hid_free(s->hid);
    }
    free(s);
}
int sdk_open_udp(Sdk *s, uint16_t port, allblue_packet_detail_fn callback, void *ctx) {
    allblue_udp_endpoint_t ep = {.struct_size = sizeof(ep), .remote_host = "127.0.0.1", .remote_port = port};
    int status = allblue_open_udp(&ep, &s->ch);
    return status ? status : allblue_channel_watch_packet_details(s->ch, callback, ctx, &s->watch[0]);
}
static void discovered(const allblue_net_detail_t *d, void *ctx) {
    if (!d->service_type) {
        net_payload(ctx, d->host, d->port, d->raw_probe_response, d->raw_probe_length);
        return;
    }
    int id = 0, mode = 0;
    for (size_t i = 0; i < d->txt_count; i++) {
        const allblue_txt_record_t *r = &d->txt_records[i];
        if (r->length != 3) continue;
        id |= !strcmp(r->key, "id") && !memcmp(r->value, "176", 3);
        mode |= !strcmp(r->key, "mode") && !memcmp(r->value, "raw", 3);
    }
    net_service(ctx, d->host, d->port, allblue_net_service_instance_name(d),
                d->hostname, d->service_type, id && mode);
}
int sdk_discover(Sdk *s, uint16_t port, uint16_t local_port, void *ctx) {
    const char *host = "127.0.0.1", *type = "_pdl-datastream._tcp";
    allblue_network_binding_t binding = {.local_ip = host};
    allblue_net_discovery_options_t opts = {.struct_size = sizeof(opts), .bind = &binding};
    uint8_t query[] = {7, 8};
    allblue_udp_probe_t probes[2];
    char dest[32];
    if (local_port) {
        for (size_t i = 0; i < 2; i++)
            probes[i] = (allblue_udp_probe_t){3, host, port, local_port, 5000, &query[i], 1};
        opts.udp_probes = probes;
        opts.udp_probe_count = 2;
    } else {
        snprintf(dest, sizeof(dest), "%s:%u", host, port);
        opts.mdns_destination = dest;
        opts.mdns_service_types = &type;
        opts.mdns_service_count = 1;
    }
    return allblue_discover_net(&opts, discovered, ctx, &s->scan);
}
struct ExpectedPoint {
    char ssid[32], bssid[32];
    int mhz, security, band, matches;
};
static int radio_matches(const allblue_wifi_radio_t *r, const char *bssid, unsigned mhz, int band, int has_signal) {
    return r && r->bssid && !strcmp(r->bssid, bssid) && r->frequency_mhz == mhz &&
           r->band == band && r->has_rssi == has_signal && (!has_signal || r->rssi_dbm == -60) && !r->has_timestamp;
}
static void scan_point(const allblue_wifi_access_point_t *ap, void *ctx) {
    struct ExpectedPoint *e = ctx;
    if (strcmp(ap->ssid, e->ssid)) return;
    if (ap->security == e->security && radio_matches(allblue_wifi_access_point_radio(ap),
            e->bssid, (unsigned)e->mhz, e->band, e->security == 3)) e->matches++;
}
int sdk_wifi_ap(int index, int mhz, int security) {
    const int bands[] = {1, 2, 3, 2};
    struct ExpectedPoint expected = {.mhz = mhz, .security = security, .band = bands[index]};
    snprintf(expected.ssid, sizeof(expected.ssid), "Office-%d", index);
    snprintf(expected.bssid, sizeof(expected.bssid), "02:00:00:00:00:0%d", index);
    return !allblue_wifi_scan(3000, scan_point, &expected) && expected.matches == 1;
}
static void current_network(const allblue_wifi_info_t *info, void *ctx) {
    *(int *)ctx = !strcmp(info->ssid, "Office-2") &&
        radio_matches(allblue_wifi_info_radio(info), "02:00:00:00:00:02", 5955, 3, 0);
}
int sdk_wifi_current(void) {
    int matches = 0;
    return !allblue_wifi_current(current_network, &matches) && matches;
}
int sdk_wifi_connect(allblue_wifi_cancellation_t *token) {
    allblue_wifi_config_t config = {.struct_size = sizeof(config), .ssid = "Office-0",
                                    .timeout_ms = 5000, .cancellation = token};
    allblue_wifi_session_t *session = NULL;
    int matches = 0;
    int status = allblue_wifi_connect(&config, current_network, &matches, &session);
    allblue_wifi_session_close(session);
    return status;
}
int sdk_open_tcp(Sdk *s, uint16_t port) {
    allblue_network_binding_t binding = {.local_ip = "127.0.0.1"};
    allblue_tcp_endpoint_t ep = {.struct_size = sizeof(ep), .host = binding.local_ip,
                                 .port = port, .bind = &binding};
    return allblue_open_tcp(&ep, &s->ch);
}
int sdk_open(Sdk *s, Peer *p, int cap, int mode) {
    allblue_custom_driver_vtable_t table = contract_table(p);
    return allblue_open_custom(&table, cap, mode, &s->ch);
}
int sdk_hid_open(Sdk *s, Peer *p, int features) {
    allblue_hid_custom_vtable_t table = contract_hid_table(p, features);
    return allblue_hid_open_custom(&table, &s->hid);
}
int sdk_read(Sdk *s, uint8_t *b, size_t n, int ms, size_t *len) {
    return allblue_channel_read(s->ch, b, n, ms, len);
}
int sdk_exact(Sdk *s, uint8_t *b, size_t n, int ms) { return allblue_channel_read_exact(s->ch, b, n, ms); }
int sdk_poll(Sdk *s, uint8_t *b, size_t n, size_t *len) { return allblue_channel_try_read(s->ch, b, n, len); }
int sdk_write(Sdk *s, const uint8_t *b, size_t n) {
    return allblue_channel_write(s->ch, b, n, ALLBLUE_WRITE_DEFAULT);
}
const char *sdk_message(Sdk *s) {
    (void)s;
    return allblue_last_error_message();
}
int sdk_clear(Sdk *s) { return allblue_channel_clear_read_buffer(s->ch); }
int sdk_close(Sdk *s) { return allblue_channel_close(s->ch); }
static void parse(const uint8_t *p, size_t n, int32_t *credits, int32_t *mtu, void *ctx) {
    (void)ctx;
    *credits = n ? p[0] : 0;
    *mtu = n >= 3 ? (p[1] | (p[2] << 8)) : 0;
}
int sdk_flow(Sdk *s, int credits, int mtu) {
    allblue_custom_flow_t flow = {sizeof(flow), (uint32_t)credits, (uint32_t)mtu, parse, NULL};
    return allblue_channel_set_custom_flow(s->ch, credits < 0 ? NULL : &flow);
}
int sdk_watch(Sdk *s, int slot, Receive cb, void *ctx) {
    return allblue_channel_watch(s->ch, cb, ctx, &s->watch[slot]);
}
int sdk_unwatch(Sdk *s, int slot) { return allblue_channel_unwatch(s->ch, s->watch[slot]); }
int sdk_state_watch(Sdk *s, allblue_watch_state_fn cb, void *ctx) {
    return allblue_channel_watch_state(s->ch, cb, ctx, &s->state);
}
int sdk_output(Sdk *s, uint8_t id, const uint8_t *b, size_t n, size_t *len) {
    return allblue_hid_write_output_report(s->hid, id, b, n, len);
}
int sdk_send(Sdk *s, uint8_t id, const uint8_t *b, size_t n) {
    return allblue_hid_send_feature_report(s->hid, id, b, n);
}
int sdk_feature(Sdk *s, uint8_t id, uint8_t *b, size_t n, size_t *len) {
    return allblue_hid_get_feature_report(s->hid, id, b, n, len);
}
int sdk_input(Sdk *s, uint8_t *id, uint8_t *b, size_t n, int ms, size_t *len) {
    return allblue_hid_read_input_report(s->hid, id, b, n, ms, len);
}
int sdk_hid_watch(Sdk *s, allblue_hid_watch_report_fn cb, void *ctx) {
    return allblue_hid_watch_input_reports(s->hid, cb, ctx, &s->reports);
}
int sdk_hid_clear(Sdk *s) { return allblue_hid_clear_read_buffer(s->hid); }
int sdk_hid_close(Sdk *s) { return allblue_hid_close(s->hid); }
