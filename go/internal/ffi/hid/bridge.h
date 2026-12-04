#ifndef GO_ALLBLUE_HID_BRIDGE_H
#define GO_ALLBLUE_HID_BRIDGE_H
#include <stdlib.h>
#include <allblue/allblue_hid.h>
extern void goHidDiscoveryReady(uintptr_t);
extern void goHidReport(uint8_t, uint8_t*, size_t, uintptr_t);
static inline void discovery_ready(void* ctx) {
    goHidDiscoveryReady((uintptr_t)ctx);
}
static inline void report_bridge(uint8_t id, const uint8_t* p, size_t n, void* h) {
    goHidReport(id,(uint8_t*)p,n,(uintptr_t)h);
}
static inline int32_t discover(uintptr_t h, allblue_hid_discover_watcher_t** out) {
    return allblue_hid_discover_watcher_open(0,discovery_ready,(void*)h,out);
}
static inline int32_t watch(allblue_hid_device_t* dev, uintptr_t h, uint64_t* id) {
    return allblue_hid_watch_input_reports(dev,report_bridge,(void*)h,id);
}
#endif
