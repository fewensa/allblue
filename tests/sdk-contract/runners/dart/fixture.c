/* Flat peer controls shared by FFI, JNI and Node test entry points. Only the
 * peer touches these functions. SDK operations run in the language wrappers. */
#include "contract_peer.h"
#include <stdlib.h>
#include <string.h>

int32_t contract_missing_ff03_mode(void);
int contract_open_hid(int features, Peer **peer, allblue_hid_device_t **out) {
    *peer = contract_new(0);
    allblue_hid_custom_vtable_t table = contract_hid_table(*peer, features);
    int rc = allblue_hid_open_custom(&table, out);
    if (rc) {
        contract_free(*peer);
        *peer = NULL;
    }
    return rc;
}


void *fixture_open(Peer **peer, int cap, int mode, int mtu, int fallback) {
    allblue_channel_t *ch = NULL;
    if (fallback) mode = contract_missing_ff03_mode();
    return allblue_contract_peer_open((size_t)cap, mode, (size_t)mtu, peer, &ch) ? NULL : ch;
}

void *fixture_hid(Peer **peer, int features) {
    allblue_hid_device_t *hid = NULL;
    return contract_open_hid(features, peer, &hid) ? NULL : hid;
}

int fixture_control(Peer *peer, const char *op, int arg, int second, const uint8_t *bytes, size_t n) {
    if (!strcmp(op, "PEER_PUSH_RX")) allblue_contract_peer_push_rx(peer, bytes, n);
    else if (!strcmp(op, "PEER_PUSH_FLOW")) allblue_contract_peer_push_flow(peer, bytes, n);
    else if (!strcmp(op, "PEER_SCHEDULE_RX")) allblue_contract_peer_schedule_rx(peer, arg, bytes, n);
    else if (!strcmp(op, "PEER_SCHEDULE_FLOW")) allblue_contract_peer_schedule_flow(peer, arg, bytes, n);
    else if (!strcmp(op, "PEER_FLOW_AFTER_TX")) contract_flow_after_tx(peer, arg, bytes, n);
    else if (!strcmp(op, "PEER_INPUT")) allblue_contract_hid_peer_push_input(peer, (uint8_t)arg, bytes, n);
    else if (!strcmp(op, "PEER_TX_RULE")) allblue_contract_peer_set_tx_rule(peer, arg, second, 0);
    else if (!strcmp(op, "PEER_READY")) allblue_contract_peer_set_write_ready(peer, arg);
    else if (!strcmp(op, "PEER_SCHEDULE_READY")) allblue_contract_peer_schedule_write_ready(peer, arg);
    else if (!strcmp(op, "SCHEDULE_DISCONNECT")) allblue_contract_peer_schedule_disconnect(peer, arg);
    else if (!strcmp(op, "ASSERT_PACKET") || !strcmp(op, "ASSERT_OUTPUT") || !strcmp(op, "ASSERT_TX_EMPTY")) {
        uint8_t id = 0;
        size_t size = 0;
        uint8_t *buf = malloc(n ? n : 1);
        if (!buf) abort();
        int hid = !strcmp(op, "ASSERT_OUTPUT");
        int rc = hid ? allblue_contract_hid_peer_pop_output(peer, &id, buf, n, &size)
                     : allblue_contract_peer_pop_tx_packet(peer, buf, n, &size);
        int ok = !strcmp(op, "ASSERT_TX_EMPTY") ? rc == -4 :
                 rc == 0 && (!hid || id == arg) && size == n && (!n || !memcmp(buf, bytes, n));
        free(buf);
        return ok ? 0 : -1;
    } else return -2;
    return 0;
}
