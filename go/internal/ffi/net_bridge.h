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
static inline allblue_status_t net_discover(allblue_net_discovery_options_t *opts, uintptr_t h, allblue_discoverer_t **out) {
    return allblue_discover_net(opts, net_device, (void *)h, out);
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
