#ifndef GO_ALLBLUE_NET_BRIDGE_H
#define GO_ALLBLUE_NET_BRIDGE_H
#include "bridge.h"

extern void goNetDevice(allblue_net_detail_t *, uintptr_t);
extern void goAccessPoint(allblue_wifi_access_point_t *, uintptr_t);
extern void goHotspotInfo(allblue_wifi_info_t *, uintptr_t);
static inline void net_device(const allblue_net_detail_t *p, void *ctx) {
    goNetDevice((allblue_net_detail_t *)p, (uintptr_t)ctx);
}
static inline void access_point(const allblue_wifi_access_point_t *p, void *ctx) {
    goAccessPoint((allblue_wifi_access_point_t *)p, (uintptr_t)ctx);
}
static inline void hotspot_info(const allblue_wifi_info_t *p, void *ctx) {
    goHotspotInfo((allblue_wifi_info_t *)p, (uintptr_t)ctx);
}
extern void goNetFinished(int32_t, char *, uintptr_t);
extern void goNetInterface(allblue_net_interface_t *, uintptr_t);
static inline void net_finished(int32_t status, const char *message, void *ctx) {
    goNetFinished(status, (char *)message, (uintptr_t)ctx);
}
static inline void net_interface(const allblue_net_interface_t *row, void *ctx) {
    goNetInterface((allblue_net_interface_t *)row, (uintptr_t)ctx);
}
static inline allblue_status_t net_interfaces(uintptr_t ctx) {
    return allblue_net_interfaces(net_interface, (void *)ctx);
}
static inline allblue_status_t net_discover(allblue_net_discovery_options_t *opts, uint8_t interactive, uintptr_t h, allblue_discoverer_t **out) {
    opts->on_finished = net_finished;
    return allblue_discover_net_with_access(opts, interactive, NULL, net_device, (void *)h, out);
}
static inline allblue_status_t wifi_scan(uint32_t ms, uintptr_t h) {
    return allblue_wifi_scan(ms, access_point, (void *)h);
}
static inline allblue_status_t wifi_current(uintptr_t h) {
    return allblue_wifi_current(hotspot_info, (void *)h);
}
static inline allblue_status_t wifi_connect(allblue_wifi_config_t *opts, uintptr_t h, allblue_wifi_session_t **out) {
    return allblue_wifi_connect(opts, hotspot_info, (void *)h, out);
}
#endif
