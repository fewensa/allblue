/* Hosted ABI provider for the Java/Kotlin BLE contract. The channel lifetime is real. */
#include <allblue/allblue.h>
#include <stdlib.h>
#include <string.h>

static void bind_sink(void *ctx, allblue_custom_sink_t *sink) { (void)ctx; allblue_custom_sink_free(sink); }
static size_t mtu(void *ctx) { (void)ctx; return 64; }
static uint8_t ready(void *ctx) { (void)ctx; return 1; }
static allblue_status_t write_packet(void *ctx, const uint8_t *p, size_t n, size_t *sent) {
    (void)ctx; (void)p; *sent = n; return ALLBLUE_OK;
}

allblue_status_t allblue_open_ble(const allblue_ble_open_opts_t *o, allblue_channel_t **out) {
    if (o->struct_size != sizeof(*o) || strcmp(o->device_id, "fixture") ||
        o->preferred_mtu != 247 || o->write_stall_timeout_ms != 120 ||
        !o->ivt_fallback_on_credit_timeout || o->inter_chunk_delay_ms != 8 || o->profile_candidate_count != 2)
        return ALLBLUE_ERR_INVALID_ARG;
    const allblue_ble_profile_candidate_t *c = o->profile_candidates;
    if (c[0].service.kind != 0 || strcmp(c[0].service.value, "FF00") || strcmp(c[0].flow.value, "FF03") ||
        c[1].service.kind != 1 || strcmp(c[1].service.value, "0000fff0-") ||
        c[1].write.kind != 2 || strcmp(c[1].write.value, "*fff1*") || c[1].flow.value != NULL)
        return ALLBLUE_ERR_INVALID_ARG;
    allblue_custom_driver_vtable_t driver = {.struct_size=sizeof(driver), .on_bind_sink=bind_sink,
        .max_packet_size=mtu, .is_write_ready=ready, .write_packet=write_packet};
    return allblue_open_custom(&driver, 0, ALLBLUE_WRITE_DEFAULT, out);
}

/* Route the SDK's public open through this hosted BLE provider, preserving
 * the real native control and the fixture's typed GATT option checks. */
allblue_status_t allblue_open_with_options(const allblue_endpoint_t *endpoint,
        const allblue_open_options_t *options, allblue_channel_t **out) {
    if (!endpoint || endpoint->struct_size != sizeof(*endpoint) || endpoint->kind != 1 ||
        !endpoint->options || !options || options->struct_size != sizeof(*options) || options->interactive)
        return ALLBLUE_ERR_INVALID_ARG;
    if (options->control) {
        uint32_t remaining;
        allblue_status_t status = allblue_open_control_remaining(options->control, &remaining);
        if (status != ALLBLUE_OK) return status;
    }
    return allblue_open_ble(endpoint->options, out);
}

allblue_status_t allblue_ble_read_characteristic(allblue_channel_t *ch, const char *service, const char *id,
                                                uint8_t *buf, size_t cap, uint32_t ms, size_t *out) {
    (void)ch;
    if (strcmp(id, "timeout") == 0) return ALLBLUE_ERR_TIMEOUT;
    if (strcmp(id, "ambiguous") == 0 && !service) return ALLBLUE_ERR_INVALID_ARG;
    if (service && strcmp(service, "FFF0")) return ALLBLUE_ERR_NOT_FOUND;
    if (cap != 512 || ms != 2000) return ALLBLUE_ERR_INVALID_ARG;
    memset(buf, 0xa5, cap);
    *out = cap;
    return ALLBLUE_OK;
}

allblue_status_t allblue_ble_mtu(const allblue_channel_t *ch, allblue_ble_mtu_t *out) {
    (void)ch; *out = (allblue_ble_mtu_t){247, 0, 32, 32}; return ALLBLUE_OK;
}
allblue_status_t allblue_ble_profile_info(const allblue_channel_t *ch, allblue_ble_profile_info_t *out) {
    (void)ch; *out = (allblue_ble_profile_info_t){"0000fff0-0000-1000-8000-00805f9b34fb",
        "0000fff1-0000-1000-8000-00805f9b34fb", "", "", 1, ALLBLUE_WRITE_CHUNKED};
    return ALLBLUE_OK;
}

struct allblue_ble_observer { unsigned next; };
allblue_status_t allblue_ble_adapter_state(int32_t *out) { *out = 2; return ALLBLUE_OK; }
allblue_status_t allblue_ble_watch_adapter_state(allblue_ble_observer_t **out) {
    *out = calloc(1, sizeof(**out)); return *out ? ALLBLUE_OK : ALLBLUE_ERR_INTERNAL;
}
allblue_status_t allblue_ble_adapter_state_next(const allblue_ble_observer_t *w, uint32_t ms, int32_t *out) {
    (void)ms;
    static const int states[] = {2, 1, 3, 4};
    unsigned i = ((allblue_ble_observer_t *)w)->next++;
    if (i >= 4) return ALLBLUE_ERR_CANCELLED;
    *out = states[i]; return ALLBLUE_OK;
}
allblue_status_t allblue_ble_watch_mtu(const allblue_channel_t *ch, allblue_ble_observer_t **out) {
    (void)ch; return allblue_ble_watch_adapter_state(out);
}
allblue_status_t allblue_ble_mtu_next(const allblue_ble_observer_t *w, uint32_t ms, allblue_ble_mtu_t *out) {
    (void)ms;
    unsigned i = ((allblue_ble_observer_t *)w)->next++;
    if (i > 1) return ALLBLUE_ERR_CANCELLED;
    *out = (allblue_ble_mtu_t){i ? 247 : 23, 0, 0, i ? 244 : 20};
    return ALLBLUE_OK;
}
void allblue_ble_observer_cancel(const allblue_ble_observer_t *w) { (void)w; }
void allblue_ble_observer_free(allblue_ble_observer_t *w) { free(w); }
