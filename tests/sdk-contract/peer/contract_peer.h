#pragma once
#include <allblue/allblue.h>
#include <allblue/allblue_hid.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Release after closing/freeing the SDK handle and joining concurrent callers. */
typedef struct allblue_contract_peer allblue_contract_peer_t;
typedef allblue_contract_peer_t allblue_contract_hid_peer_t;
typedef allblue_contract_peer_t Peer;
Peer *contract_new(size_t max_packet_size);
void contract_free(Peer *peer);
allblue_custom_driver_vtable_t contract_table(Peer *peer);
allblue_hid_custom_vtable_t contract_hid_table(Peer *peer, int features);
int allblue_contract_peer_open(size_t cap, int32_t mode, size_t mtu, Peer **peer, allblue_channel_t **out);
int allblue_contract_hid_peer_open(Peer **peer, allblue_hid_device_t **out);
void allblue_contract_peer_push_rx(Peer *, const uint8_t *, size_t);
void allblue_contract_peer_push_flow(Peer *, const uint8_t *, size_t);
void allblue_contract_peer_set_write_ready(Peer *, int ready);
void allblue_contract_peer_set_tx_rule(Peer *, int call, int status, size_t new_mtu);
void contract_flow_after_tx(Peer *, int call, const uint8_t *, size_t);
int allblue_contract_peer_pop_tx_packet(Peer *, uint8_t *, size_t, size_t *);
void allblue_contract_peer_schedule_rx(Peer *, int delay_ms, const uint8_t *, size_t);
void allblue_contract_peer_schedule_flow(Peer *, int delay_ms, const uint8_t *, size_t);
void allblue_contract_peer_schedule_disconnect(Peer *, int delay_ms);
void allblue_contract_peer_schedule_write_ready(Peer *, int delay_ms);
void allblue_contract_hid_peer_push_input(Peer *, uint8_t, const uint8_t *, size_t);
void allblue_contract_hid_peer_schedule_input(Peer *, int delay_ms, uint8_t, const uint8_t *, size_t);
void allblue_contract_hid_peer_set_feature_slot(Peer *, uint8_t, const uint8_t *, size_t);
enum { CONTRACT_OUTPUT = 1, CONTRACT_SEND_FEATURE = 2, CONTRACT_GET_FEATURE = 4 };
void allblue_contract_hid_peer_set_status_rule(Peer *, unsigned mask, int status);
int allblue_contract_hid_peer_pop_output(Peer *, uint8_t *, uint8_t *, size_t, size_t *);
void contract_join(Peer *);
#ifdef __cplusplus
}
#endif
