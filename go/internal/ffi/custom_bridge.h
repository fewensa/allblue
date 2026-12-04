#include "bridge.h"

extern allblue_status_t goDriverAttach(uintptr_t, allblue_custom_sink_t *);
extern void goDriverDetach(uintptr_t);
extern void goDriverDestroy(uintptr_t);
extern allblue_status_t goDriverClose(uintptr_t);
extern size_t goDriverPacketSize(uintptr_t);
extern uint8_t goDriverReady(uintptr_t);
extern allblue_status_t goDriverWrite(uintptr_t, uint8_t *, size_t, allblue_custom_write_t *, size_t *, uint8_t *);
extern allblue_status_t goDriverProfile(uintptr_t, allblue_ble_profile_info_t *);
extern allblue_status_t goDriverRead(uintptr_t, char *, char *, uint32_t, uint8_t *, size_t, size_t *);
extern allblue_status_t goDriverMtu(uintptr_t, uint32_t, allblue_ble_mtu_t *);

static inline allblue_status_t driver_attach(void *ctx, allblue_custom_sink_t *sink) {
    return goDriverAttach((uintptr_t)ctx, sink);
}
static inline void driver_detach(void *ctx, allblue_custom_sink_t *sink) {
    (void)sink;
    goDriverDetach((uintptr_t)ctx);
}
static inline void driver_destroy(void *ctx) { goDriverDestroy((uintptr_t)ctx); }
static inline allblue_status_t driver_close(void *ctx) { return goDriverClose((uintptr_t)ctx); }
static inline size_t driver_packet_size(void *ctx) { return goDriverPacketSize((uintptr_t)ctx); }
static inline uint8_t driver_ready(void *ctx) { return goDriverReady((uintptr_t)ctx); }
static inline allblue_status_t driver_write(void *ctx, const uint8_t *data, size_t len,
        const allblue_custom_write_t *control, size_t *written, uint8_t *uncertain) {
    return goDriverWrite((uintptr_t)ctx, (uint8_t *)data, len, (allblue_custom_write_t *)control, written, uncertain);
}
static inline allblue_status_t driver_profile(void *ctx, allblue_ble_profile_info_t *out) {
    return goDriverProfile((uintptr_t)ctx, out);
}
static inline allblue_status_t driver_read(void *ctx, const char *service, const char *characteristic,
        uint32_t ms, uint8_t *data, size_t cap, size_t *len) {
    return goDriverRead((uintptr_t)ctx, (char *)service, (char *)characteristic, ms, data, cap, len);
}
static inline allblue_status_t driver_mtu(void *ctx, uint32_t peer, allblue_ble_mtu_t *out) {
    return goDriverMtu((uintptr_t)ctx, peer, out);
}
static inline uint8_t driver_cancelled(const allblue_custom_write_t *control) {
    return control->is_cancelled && control->is_cancelled(control->context);
}
static inline void driver_submitted(const allblue_custom_write_t *control) {
    if (control->submitted) control->submitted(control->context);
}

static inline allblue_status_t open_driver(uintptr_t ctx, int32_t ownership, int32_t framing,
        int32_t confirmation, uint8_t observes_submission, size_t ring, int32_t mode,
        uint8_t has_gatt, uint8_t observes_mtu, allblue_channel_t **out) {
    const allblue_custom_gatt_t gatt = {
        .struct_size = sizeof(gatt), .observes_mtu = observes_mtu,
        .profile_info = driver_profile, .read_value = driver_read, .mtu = driver_mtu,
    };
    const allblue_custom_driver_v2_t table = {
        .struct_size = sizeof(table), .driver_ctx = (void *)ctx,
        .framing = framing, .confirmation = confirmation, .observes_submission = observes_submission,
        .attach = driver_attach, .detach = driver_detach, .max_packet_size = driver_packet_size,
        .is_write_ready = driver_ready, .write_packet = driver_write,
        .close = driver_close, .destroy = driver_destroy, .gatt = has_gatt ? &gatt : NULL,
    };
    return allblue_open_custom_v2(&table, ownership, ring, mode, out);
}
