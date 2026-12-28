#define _POSIX_C_SOURCE 200809L
#include <allblue/allblue.h>
#include "loopback_driver.h"
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static struct loopback_driver driver;

allblue_status_t allblue_open_ble(const allblue_ble_open_opts_t *opts, allblue_channel_t **out) {
    if (opts->struct_size != sizeof(*opts)) return ALLBLUE_ERR_INVALID_ARG;
    if (strcmp(opts->device_id, "configured") == 0) {
        if (opts->preferred_mtu != 247 || opts->write_stall_timeout_ms != 3000 ||
            !opts->ivt_fallback_on_credit_timeout || opts->inter_chunk_delay_ms != 8 ||
            opts->profile_candidate_count != 2) return ALLBLUE_ERR_INVALID_ARG;
        const allblue_ble_profile_candidate_t *c = opts->profile_candidates;
        if (c[0].service.kind != 0 || strcmp(c[0].service.value,"ff00") ||
            c[1].service.kind != 1 || strcmp(c[1].service.value,"0000fff0-") ||
            c[1].write.kind != 2 || strcmp(c[1].write.value,"0000fff1-*") ||
            c[1].flow.value || strcmp(c[1].notify.value,"fff2")) return ALLBLUE_ERR_INVALID_ARG;
    } else if (opts->preferred_mtu || opts->write_stall_timeout_ms || opts->ivt_fallback_on_credit_timeout ||
               opts->inter_chunk_delay_ms || opts->profile_candidates || opts->profile_candidate_count) {
        return ALLBLUE_ERR_INVALID_ARG;
    }
    allblue_custom_driver_vtable_t table = loopback_table(&driver);
    allblue_status_t status = allblue_open_custom(&table, 2048, ALLBLUE_WRITE_CHUNKED, out);
    if (status == ALLBLUE_OK && opts->custom_flow) {
        status = allblue_channel_set_custom_flow(*out, opts->custom_flow);
        if (status != ALLBLUE_OK) {
            allblue_channel_free(*out);
            *out = NULL;
            return status;
        }
        const uint8_t frame[] = {42, 1};
        allblue_custom_sink_push_flow_control(driver.sink, frame, sizeof(frame));
    }
    return status;
}

allblue_status_t allblue_open_with_options(const allblue_endpoint_t *endpoint,
        const allblue_open_options_t *options, allblue_channel_t **out) {
    (void)options;
    if (!endpoint || endpoint->kind != 1) return ALLBLUE_ERR_INVALID_ARG;
    return allblue_open_ble(endpoint->options, out);
}

allblue_status_t allblue_ble_read_characteristic(allblue_channel_t *ch, const char *service, const char *uuid,
                         uint8_t *buf, size_t cap, uint32_t timeout, size_t *count) {
    (void)ch;
    if (!service) return ALLBLUE_ERR_INVALID_ARG;
    if (strcmp(service,"fff0") || strcmp(uuid,"180f")) return ALLBLUE_ERR_NOT_FOUND;
    if (timeout < 20) return ALLBLUE_ERR_TIMEOUT;
    if (cap != 512) return ALLBLUE_ERR_INVALID_ARG;
    for (size_t i = 0; i < cap; i++) buf[i] = (uint8_t)i;
    *count = cap;
    return ALLBLUE_OK;
}

allblue_status_t allblue_ble_mtu(const allblue_channel_t *ch, allblue_ble_mtu_t *out) {
    (void)ch; *out = (allblue_ble_mtu_t){247,244,20,20}; return ALLBLUE_OK;
}
allblue_status_t allblue_ble_profile_info(const allblue_channel_t *ch, allblue_ble_profile_info_t *out) {
    (void)ch;
    *out = (allblue_ble_profile_info_t){"0000fff0-0000-1000-8000-00805f9b34fb",
        "0000fff1-0000-1000-8000-00805f9b34fb","0000fff2-0000-1000-8000-00805f9b34fb","",1,ALLBLUE_WRITE_CHUNKED};
    return ALLBLUE_OK;
}
allblue_status_t allblue_ble_adapter_state(int32_t *out) { *out = 2; return ALLBLUE_OK; }

struct allblue_ble_observer { unsigned index; atomic_bool cancelled; };
static allblue_status_t observer(allblue_ble_observer_t **out) {
    *out = calloc(1,sizeof(**out)); return *out ? ALLBLUE_OK : ALLBLUE_ERR_INTERNAL;
}
allblue_status_t allblue_ble_watch_adapter_state(allblue_ble_observer_t **out) { return observer(out); }
allblue_status_t allblue_ble_watch_mtu(const allblue_channel_t *ch, allblue_ble_observer_t **out) {
    (void)ch; return observer(out);
}
static allblue_status_t wait_cancel(const allblue_ble_observer_t *w, uint32_t timeout) {
    for (uint32_t i = 0; i < timeout; ++i) {
        if (atomic_load(&w->cancelled)) return ALLBLUE_ERR_CANCELLED;
        nanosleep(&(struct timespec){0,1000000}, NULL);
    }
    return ALLBLUE_ERR_TIMEOUT;
}
allblue_status_t allblue_ble_adapter_state_next(const allblue_ble_observer_t *watch, uint32_t timeout, int32_t *out) {
    struct allblue_ble_observer *w = (struct allblue_ble_observer *)watch;
    const int32_t states[] = {2,1,3,4,0};
    if (w->index == 5) return wait_cancel(w, timeout);
    *out = states[w->index++]; return ALLBLUE_OK;
}
allblue_status_t allblue_ble_mtu_next(const allblue_ble_observer_t *watch, uint32_t timeout, allblue_ble_mtu_t *out) {
    struct allblue_ble_observer *w = (struct allblue_ble_observer *)watch;
    if (w->index >= 2) return wait_cancel(w, timeout);
    *out = (allblue_ble_mtu_t){0,100,0,100};
    if (w->index++ == 1) out->peer_limit = out->effective_payload = 20;
    return ALLBLUE_OK;
}
void allblue_ble_observer_cancel(const allblue_ble_observer_t *w) {
    atomic_store(&((struct allblue_ble_observer *)w)->cancelled,1);
}
void allblue_ble_observer_free(allblue_ble_observer_t *w) { free(w); }
