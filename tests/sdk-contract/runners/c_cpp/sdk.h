#pragma once
#include "../../peer/contract_peer.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct Sdk Sdk;
typedef void (*Receive)(const uint8_t *, size_t, void *);
Sdk *sdk_new(void);
int sdk_net_transport(void);
void sdk_free(Sdk *);
int sdk_open_udp(Sdk *, uint16_t port, allblue_packet_detail_fn, void *);
int sdk_discover(Sdk *, uint16_t port, uint16_t local_port, void *);
void net_payload(void *, const char *host, uint16_t port, const uint8_t *, size_t);
void net_service(void *, const char *host, uint16_t port, const char *instance,
                 const char *hostname, const char *service, int txt_ok);
int sdk_wifi_ap(int index, int mhz, int security);
int sdk_wifi_current(void);
int sdk_wifi_connect(allblue_wifi_cancellation_t *);
int sdk_open_tcp(Sdk *, uint16_t port);
int sdk_open(Sdk *, Peer *, int cap, int mode);
int sdk_hid_open(Sdk *, Peer *, int features);
int sdk_read(Sdk *, uint8_t *, size_t, int ms, size_t *len);
int sdk_exact(Sdk *, uint8_t *, size_t, int ms);
int sdk_poll(Sdk *, uint8_t *, size_t, size_t *);
int sdk_write(Sdk *, const uint8_t *, size_t);
const char *sdk_message(Sdk *);
int sdk_clear(Sdk *);
int sdk_close(Sdk *);
int sdk_flow(Sdk *, int credits, int mtu);
int sdk_watch(Sdk *, int slot, Receive, void *);
int sdk_unwatch(Sdk *, int slot);
int sdk_state_watch(Sdk *, allblue_watch_state_fn, void *);
int sdk_output(Sdk *, uint8_t, const uint8_t *, size_t, size_t *);
int sdk_send(Sdk *, uint8_t, const uint8_t *, size_t);
int sdk_feature(Sdk *, uint8_t, uint8_t *, size_t, size_t *);
int sdk_input(Sdk *, uint8_t *, uint8_t *, size_t, int, size_t *);
int sdk_hid_watch(Sdk *, allblue_hid_watch_report_fn, void *);
int sdk_hid_clear(Sdk *);
int sdk_hid_close(Sdk *);
#ifdef __cplusplus
}
#endif
