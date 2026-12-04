/* Deterministic ExternalAccessory ABI fixture. Link against the real liballblue
 * for normal channel I/O. Only use in an isolated SDK test process. */
#include "../../../c/examples/loopback_driver.h"
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>

static const char *protocols[] = {"com.example.meter"};
static allblue_device_t meter = {
    .struct_size = sizeof(allblue_device_t), .id = "73", .name = "meter",
    .transport = ALLBLUE_TRANSPORT_CLASSIC, .paired = 1,
    .service_uuids = protocols, .service_uuids_len = 1,
};
struct allblue_accessory_watcher { atomic_uint next; };
static atomic_bool observing;
static atomic_uint selections;
static struct loopback_driver driver;

allblue_status_t allblue_classic_show_accessory_picker(uint32_t timeout) {
    if (!timeout) return ALLBLUE_ERR_INVALID_ARG;
    return atomic_fetch_add(&selections, 1) == 0 ? ALLBLUE_ERR_CANCELLED : ALLBLUE_OK;
}

allblue_status_t allblue_classic_watch_accessories(allblue_accessory_watcher **out) {
    if (!out) return ALLBLUE_ERR_INVALID_ARG;
    if (atomic_exchange(&observing, 1)) return ALLBLUE_ERR_BUSY;
    *out = calloc(1, sizeof(**out));
    if (*out) { atomic_init(&(*out)->next, 0); return ALLBLUE_OK; }
    atomic_store(&observing, 0);
    return ALLBLUE_ERR_INTERNAL;
}

allblue_status_t allblue_classic_accessory_next(const allblue_accessory_watcher *watch,
        uint8_t wait, uint8_t *attached, allblue_device_t **out) {
    (void)wait;
    if (!watch || !attached || !out) return ALLBLUE_ERR_INVALID_ARG;
    *out = NULL;
    atomic_uint *next = &((allblue_accessory_watcher *)watch)->next;
    unsigned index = atomic_load(next);
    while (index < 2) {
        if (atomic_compare_exchange_weak(next, &index, index + 1)) {
            *attached = index == 0;
            *out = &meter;
            break;
        }
    }
    return ALLBLUE_OK;
}

void allblue_classic_accessory_stop(const allblue_accessory_watcher *watch) {
    if (watch) atomic_store(&((allblue_accessory_watcher *)watch)->next, 2);
}

void allblue_classic_accessory_free(allblue_accessory_watcher *watch) {
    if (watch) { free(watch); atomic_store(&observing, 0); }
}

allblue_status_t allblue_devices(int32_t transport, allblue_device_filter_fn filter, void *ctx,
        allblue_device_t **out, size_t *count) {
    if (!out || !count) return ALLBLUE_ERR_INVALID_ARG;
    *count = transport == ALLBLUE_TRANSPORT_CLASSIC && (!filter || filter(&meter, ctx));
    *out = *count ? &meter : NULL;
    return ALLBLUE_OK;
}
void allblue_devices_free(allblue_device_t *p, size_t count) { (void)p; (void)count; }

allblue_status_t allblue_open_classic(const allblue_classic_open_opts_t *opts, allblue_channel_t **out) {
    if (!opts || !opts->device_id || !opts->mfi_protocol || strcmp(opts->device_id, meter.id) ||
            strcmp(opts->mfi_protocol, protocols[0])) return ALLBLUE_ERR_NOT_FOUND;
    allblue_custom_driver_vtable_t table = loopback_table(&driver);
    return allblue_open_custom(&table, 0, ALLBLUE_WRITE_CHUNKED, out);
}

allblue_status_t allblue_open_with_options(const allblue_endpoint_t *endpoint,
        const allblue_open_options_t *options, allblue_channel_t **out) {
    if (!endpoint || endpoint->struct_size < sizeof(*endpoint) || !options ||
            options->struct_size < sizeof(*options) || !out) return ALLBLUE_ERR_INVALID_ARG;
    if (endpoint->kind != ALLBLUE_TRANSPORT_CLASSIC) return ALLBLUE_ERR_UNSUPPORTED;
    return allblue_open_classic(endpoint->options, out);
}
