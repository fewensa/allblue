#include "sdk.h"
#include <stdlib.h>

int sdk_net_transport(void) { return ALLBLUE_TRANSPORT_NET; }
struct Sdk {
    allblue_channel_t *ch;
    allblue_hid_device_t *hid;
    uint64_t watch[8], state, reports;
};
Sdk *sdk_new(void) { return calloc(1, sizeof(Sdk)); }
void sdk_free(Sdk *s) {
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
