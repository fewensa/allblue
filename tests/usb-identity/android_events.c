/* Android hotplug ABI records for hosted binding tests. The production native
 * queue and Android UsbManager integration have separate native/host tests. */
#include <allblue/allblue.h>
#include <stdlib.h>
#include <string.h>

struct allblue_usb_hotplug { int kind; };
static const allblue_usb_interface_t interface = {
    .number = 4, .alternate_setting = 1, .class_code = 7, .subclass_code = 1,
    .protocol_code = 2, .endpoint_count = 2 };

allblue_status_t allblue_device_usb_interfaces(const allblue_device_t *d,
        const allblue_usb_interface_t **out, size_t *count) {
    *count = d->path != NULL;
    *out = *count ? &interface : NULL;
    return ALLBLUE_OK;
}
allblue_status_t allblue_usb_watch_hotplug(allblue_usb_hotplug_t **out) {
    *out = calloc(1, sizeof(**out));
    return *out ? ALLBLUE_OK : ALLBLUE_ERR_IO;
}
allblue_status_t allblue_usb_hotplug_next(const allblue_usb_hotplug_t *p, uint32_t timeout,
        int32_t *kind, allblue_device_t **out) {
    (void)timeout;
    *out = NULL;
    *kind = 0;
    if (p->kind == 3) return ALLBLUE_OK;
    allblue_device_t *d = calloc(1, sizeof(*d));
    if (!d) return ALLBLUE_ERR_IO;
    *kind = ++((allblue_usb_hotplug_t *)p)->kind;
    *d = (allblue_device_t){.struct_size=sizeof(*d), .id="attachment-a", .name="Scale",
        .path="/dev/bus/usb/001/004", .transport=ALLBLUE_TRANSPORT_USB,
        .vid=0x1209, .pid=1, .interface_number=-1, .serial_number=*kind == 1 ? NULL : "duplicate"};
    *out = d;
    return ALLBLUE_OK;
}
void allblue_usb_hotplug_close(allblue_usb_hotplug_t *p) { free(p); }
