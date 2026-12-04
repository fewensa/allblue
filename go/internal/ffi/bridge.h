#ifndef GO_ALLBLUE_BRIDGE_H
#define GO_ALLBLUE_BRIDGE_H
#include <stdlib.h>
#include <allblue/allblue.h>

extern void goAllblueData(uint8_t *, size_t, uintptr_t);
extern void goAllbluePacket(allblue_packet_detail_t *, uintptr_t);
extern void goAllblueState(int32_t, uintptr_t);
extern void goClassicComplete(uintptr_t);
extern void goClassicDevice(allblue_device_t *, uintptr_t);
extern void goAllblueDevice(allblue_device_t *, uintptr_t);
extern void goAllblueFlow(uint8_t *, size_t, int32_t *, int32_t *, uintptr_t);
static inline void data_bridge(const uint8_t *p, size_t n, void *token) {
    goAllblueData((uint8_t *)p, n, (uintptr_t)token);
}
static inline void state_bridge(int32_t value, void *token) {
    goAllblueState(value, (uintptr_t)token);
}
static inline void packet_bridge(const allblue_packet_detail_t *p, void *token) {
    goAllbluePacket((allblue_packet_detail_t *)p, (uintptr_t)token);
}
static inline void device_bridge(const allblue_device_t *p, void *token) {
    goAllblueDevice((allblue_device_t *)p, (uintptr_t)token);
}
static inline void classic_device(const allblue_device_t *p, void *token) {
    goClassicDevice((allblue_device_t *)p, (uintptr_t)token);
}
static inline void classic_complete(void *token) {
    goClassicComplete((uintptr_t)token);
}
static inline allblue_status_t classic_scan(uint8_t cached, uintptr_t h, allblue_discoverer_t **out) {
    return allblue_discover_classic(cached, classic_complete, NULL, classic_device, (void *)h, out);
}
static inline void flow_bridge(const uint8_t *p, size_t n, int32_t *credits, int32_t *mtu, void *token) {
    goAllblueFlow((uint8_t *)p, n, credits, mtu, (uintptr_t)token);
}
static inline allblue_custom_flow_t flow_config(uint32_t credits, uint32_t mtu, uintptr_t token) {
    return (allblue_custom_flow_t){sizeof(allblue_custom_flow_t),credits,mtu,flow_bridge,(void *)token};
}
static inline allblue_status_t watch_data(allblue_channel_t *p, uintptr_t h, uint64_t *id) {
    return allblue_channel_watch(p, data_bridge, (void *)h, id);
}
static inline allblue_status_t watch_packets(allblue_channel_t *p, uintptr_t h, uint64_t *id) {
    return allblue_channel_watch_packet_details(p, packet_bridge, (void *)h, id);
}
static inline allblue_status_t watch_state(allblue_channel_t *p, uintptr_t h, uint64_t *id) {
    return allblue_channel_watch_state(p, state_bridge, (void *)h, id);
}
static inline allblue_status_t discover(int32_t transport, uint8_t interactive, uintptr_t h, allblue_discoverer_t **out) {
    return allblue_discover_with_options(transport,interactive,NULL,device_bridge,(void *)h,out);
}
#endif
