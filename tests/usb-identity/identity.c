#include <allblue/allblue.h>
#include <assert.h>
#include <string.h>

static allblue_usb_open_opts_t endpoint(const allblue_device_t *d) {
    return (allblue_usb_open_opts_t){.struct_size = sizeof(allblue_usb_open_opts_t),
        .vid = d->vid, .pid = d->pid, .device_id = d->id, .serial_number = d->serial_number,
        .interface_number = d->interface_number, .in_endpoint = -1, .out_endpoint = -1, .android_fd = -1};
}
static void probe(allblue_usb_open_opts_t *target, uint8_t receipt) {
    allblue_channel_t *ch = NULL;
    uint8_t tx = 0x53, rx = 0;
    assert(allblue_open_usb(target, &ch) == ALLBLUE_OK);
    assert(allblue_channel_write(ch, &tx, 1, ALLBLUE_WRITE_DEFAULT) == ALLBLUE_OK);
    assert(allblue_channel_read_exact(ch, &rx, 1, 2000) == ALLBLUE_OK && rx == receipt);
    assert(allblue_channel_close(ch) == ALLBLUE_OK);
    allblue_channel_free(ch);
}
int main(void) {
    allblue_usb_hotplug_t *watch = NULL;
    assert(allblue_usb_watch_hotplug(&watch) == ALLBLUE_OK);
    for (int expected = 1; expected <= 3; expected++) {
        int32_t kind;
        allblue_device_t *event;
        assert(allblue_usb_hotplug_next(watch, 0, &kind, &event) == ALLBLUE_OK && kind == expected);
        assert(strcmp(event->id, "attachment-a") == 0 && strcmp(event->path, "/dev/bus/usb/001/004") == 0);
        const allblue_usb_interface_t *fields;
        size_t n;
        assert(allblue_device_usb_interfaces(event, &fields, &n) == ALLBLUE_OK && n == 1);
        assert(fields[0].number == 4 && fields[0].protocol_code == 2);
        allblue_devices_free(event, 1);
    }
    allblue_usb_hotplug_close(watch);
    allblue_device_t *rows;
    size_t count;
    assert(allblue_devices(ALLBLUE_TRANSPORT_USB, NULL, NULL, &rows, &count) == ALLBLUE_OK && count == 2);
    size_t first = strstr(rows[0].id, "&AAA&") == NULL;
    allblue_usb_open_opts_t a = endpoint(&rows[first]), b = endpoint(&rows[1-first]);
    probe(&a, 'A');
    allblue_channel_t *stale = NULL;
    assert(allblue_open_usb(&a, &stale) == ALLBLUE_ERR_NOT_FOUND && !stale);
    probe(&b, 'B');
    allblue_devices_free(rows, count);
}
