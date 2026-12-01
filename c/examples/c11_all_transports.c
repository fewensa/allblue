#include <allblue/allblue.h>
#ifdef ALLBLUE_ENABLE_HID
#include <allblue/allblue_hid.h>
#endif
#include <stdio.h>
#include <string.h>

/* Enumerate with no arguments, or open a discovered device by ID.
 * Keep borrowed device fields inside the lifetime of the snapshot. */
static allblue_status_t open_device(const allblue_device_t *d, allblue_channel_t **out) {
    switch (d->transport) {
    case ALLBLUE_TRANSPORT_BLE: {
        allblue_ble_open_opts_t opts = {.struct_size = sizeof(opts), .device_id = d->id,
            .write_with_response = -1, .write_mode = ALLBLUE_WRITE_CHUNKED};
        return allblue_open_ble(&opts, out);
    }
    case ALLBLUE_TRANSPORT_CLASSIC: {
        allblue_classic_open_opts_t opts = {.struct_size = sizeof(opts), .device_id = d->id, .secure = 1};
        return allblue_open_classic(&opts, out);
    }
    case ALLBLUE_TRANSPORT_USB: {
        allblue_usb_open_opts_t opts = {.struct_size = sizeof(opts), .vid = d->vid, .pid = d->pid,
            .serial_number = d->serial_number, .interface_number = d->interface_number,
            .in_endpoint = -1, .out_endpoint = -1, .android_fd = -1};
        return allblue_open_usb(&opts, out);
    }
    case ALLBLUE_TRANSPORT_SERIAL: {
        allblue_serial_open_opts_t opts = {.struct_size = sizeof(opts), .path = d->path,
            .baud_rate = 115200, .android_fd = -1};
        return allblue_open_serial(&opts, out);
    }
    default: return ALLBLUE_ERR_UNSUPPORTED;
    }
}

int main(int argc, char **argv) {
    allblue_device_t *devices = NULL;
    size_t count = 0;
    allblue_status_t status = allblue_devices(ALLBLUE_TRANSPORT_ALL, NULL, NULL, &devices, &count);
    if (status != ALLBLUE_OK) return 1;
    int result = argc > 1;
    for (size_t i = 0; i < count; ++i) {
        const allblue_device_t *d = &devices[i];
        printf("%d %s\n", (int)d->transport, d->id);
        if (argc == 2 && strcmp(d->id, argv[1]) == 0) {
            allblue_channel_t *ch = NULL;
            status = open_device(d, &ch);
            if (status == ALLBLUE_OK) {
                printf("Maximum packet: %zu bytes\n", allblue_channel_max_packet_size(ch));
                status = allblue_channel_close(ch);
                allblue_channel_free(ch);
            } else fprintf(stderr, "%s\n", allblue_last_error_message());
            result = status != ALLBLUE_OK;
            break;
        }
    }
    allblue_devices_free(devices, count);
#ifdef ALLBLUE_ENABLE_HID
    allblue_hid_info_t *infos = NULL;
    if (allblue_hid_devices(NULL, NULL, &infos, &count) != ALLBLUE_HID_OK) return 1;
    for (size_t i = 0; i < count; ++i) {
        printf("HID %s\n", infos[i].id);
        if (argc == 2 && strcmp(infos[i].id, argv[1]) == 0) {
            allblue_hid_device_t *dev = NULL;
            result = allblue_hid_open(infos[i].id, &dev) != ALLBLUE_HID_OK;
            if (!result) {
                result = allblue_hid_close(dev) != ALLBLUE_HID_OK;
                allblue_hid_free(dev);
            }
        }
    }
    allblue_hid_devices_free(infos, count);
#endif
    return result;
}
