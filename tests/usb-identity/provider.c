/* Hosted USB ABI fixture. Two otherwise identical interfaces return different
 * receipt bytes. Closing the first channel simulates unplugging its interface. */
#include "allblue/allblue.h"
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>

static const char *ids[] = {
    "USB\\VID_1209&PID_0001&MI_01\\7&AAA&0&0001",
    "USB\\VID_1209&PID_0001&MI_01\\7&BBB&0&0001"
};
static atomic_bool unplugged;
static atomic_bool grants[2];

static const char *device_id(size_t i) {
    return getenv("USB_FIXTURE_ACCESS") ? (i == 0 ? "attachment-a" : "attachment-b") : ids[i];
}

int fixture_index(const allblue_usb_open_opts_t *ep) {
    if (!ep || !ep->device_id || ep->vid != 0x1209 || ep->pid != 1 || ep->interface_number != (getenv("USB_FIXTURE_ACCESS") ? -1 : 1))
        return -1;
    for (size_t i = 0; i < 2; i++)
        if (!strcmp(ep->device_id, device_id(i)) && (i || !atomic_load(&unplugged))) return (int)i;
    return -1;
}
int fixture_granted(int i) { return atomic_load(&grants[i]); }
void fixture_grant(int i) { atomic_store(&grants[i], 1); }
const char *fixture_id(int i) { return device_id((size_t)i); }

allblue_status_t allblue_devices(int32_t transport, allblue_device_filter_fn filter, void *ctx,
                                 allblue_device_t **out, size_t *count) {
    if (transport != ALLBLUE_TRANSPORT_USB) return ALLBLUE_ERR_INVALID_ARG;
    *out = calloc(2, sizeof(**out));
    if (!*out) return ALLBLUE_ERR_IO;
    *count = 0;
    for (size_t i = atomic_load(&unplugged) ? 1 : 0; i < 2; i++) {
        allblue_device_t row = { .struct_size = sizeof(row), .id = device_id(i),
            .vid = 0x1209, .pid = 1, .serial_number = getenv("USB_FIXTURE_SERIAL"),
            .transport = ALLBLUE_TRANSPORT_USB, .interface_number = 1 };
        if (getenv("USB_FIXTURE_ACCESS")) {
            row.interface_number = -1;
            row.path = i ? "/dev/bus/usb/001/005" : "/dev/bus/usb/001/004";
            row.serial_number = atomic_load(&grants[i]) ? "duplicate" : NULL;
        }
        if (!filter || filter(&row, ctx)) (*out)[(*count)++] = row;
    }
    return ALLBLUE_OK;
}

void allblue_devices_free(allblue_device_t *p, size_t n) { (void)n; free(p); }

typedef struct { uint8_t receipt; allblue_custom_sink_t *sink; } Unit;
static void bind_sink(void *unit, allblue_custom_sink_t *sink) { ((Unit *)unit)->sink = sink; }
static size_t mtu(void *unit) { (void)unit; return 64; }
static uint8_t ready(void *unit) { (void)unit; return 1; }
static allblue_status_t write_probe(void *ptr, const uint8_t *bytes, size_t len, size_t *written) {
    Unit *unit = ptr;
    if (len != 1 || bytes[0] != 0x53) return ALLBLUE_ERR_INVALID_ARG;
    allblue_custom_sink_push_data(unit->sink, &unit->receipt, 1);
    *written = len;
    return ALLBLUE_OK;
}
static allblue_status_t close_unit(void *ptr) {
    if (((Unit *)ptr)->receipt == 'A') atomic_store(&unplugged, 1);
    return ALLBLUE_OK;
}
static void destroy(void *ptr) {
    allblue_custom_sink_free(((Unit *)ptr)->sink);
    free(ptr);
}

allblue_status_t allblue_open_usb(const allblue_usb_open_opts_t *ep, allblue_channel_t **out) {
    if (!ep || !ep->device_id || ep->vid != 0x1209 || ep->pid != 1 || ep->interface_number != (getenv("USB_FIXTURE_ACCESS") ? -1 : 1))
        return ALLBLUE_ERR_INVALID_ARG;
    int index = fixture_index(ep);
    if (index < 0) return ALLBLUE_ERR_NOT_FOUND;
    if (getenv("USB_FIXTURE_ACCESS") && !fixture_granted(index)) return ALLBLUE_ERR_PERMISSION;
    Unit *unit = calloc(1, sizeof(*unit));
    if (!unit) return ALLBLUE_ERR_IO;
    unit->receipt = (uint8_t)('A' + index);
    allblue_custom_driver_vtable_t vt = {
        .struct_size = sizeof(vt), .driver_ctx = unit, .on_bind_sink = bind_sink,
        .max_packet_size = mtu, .is_write_ready = ready, .write_packet = write_probe,
        .close = close_unit, .destroy = destroy };
    return allblue_open_custom(&vt, 4096, ALLBLUE_WRITE_DEFAULT, out);
}
