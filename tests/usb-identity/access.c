#include <allblue/allblue.h>
#include <assert.h>
#include <stdlib.h>
#include <string.h>

static void receipt(allblue_channel_t *ch, uint8_t expected) {
    uint8_t tx = 0x53, rx;
    assert(allblue_channel_write(ch, &tx, 1, ALLBLUE_WRITE_DEFAULT) == ALLBLUE_OK);
    assert(allblue_channel_read_exact(ch, &rx, 1, 2000) == ALLBLUE_OK && rx == expected);
    assert(allblue_channel_close(ch) == ALLBLUE_OK);
    allblue_channel_free(ch);
}

int main(void) {
    allblue_device_t *rows = NULL;
    size_t count = 0;
    assert(allblue_devices(ALLBLUE_TRANSPORT_USB, NULL, NULL, &rows, &count) == ALLBLUE_OK && count == 2);
    for (size_t i = 0; i < count; ++i) {
        const allblue_device_t *row = &rows[i];
        assert(!row->serial_number);
        allblue_usb_open_opts_t usb = {.struct_size=sizeof(usb), .vid=row->vid, .pid=row->pid,
            .device_id=row->id, .interface_number=row->interface_number, .android_fd=-1, .in_endpoint=-1,
            .out_endpoint=-1};
        allblue_endpoint_t ep = {.struct_size=sizeof(ep), .kind=ALLBLUE_TRANSPORT_USB, .options=&usb};
        allblue_access_request_t req = {.struct_size=sizeof(req), .operation=ALLBLUE_ACCESS_OPEN, .endpoint=&ep};
        allblue_access_result_t *access = NULL;
        assert(allblue_access_status(&req, &access) == ALLBLUE_OK);
        assert(allblue_access_result_status(access) == ALLBLUE_ACCESS_PERMISSION_NEEDED);
        assert(allblue_access_result_endpoint(access) == NULL);
        allblue_access_result_free(access);
        allblue_channel_t *channel = NULL;
        allblue_open_options_t options = {.struct_size=sizeof(options)};
        assert(allblue_open_with_options(&ep, &options, &channel) == ALLBLUE_ERR_PERMISSION && !channel);
        const char *reply = getenv("USB_FIXTURE_REPLY");
        if (reply || !strcmp(row->id, "attachment-a")) {
            assert(allblue_request_access(&req, &access) == ALLBLUE_OK);
            if (reply) {
                assert(allblue_access_result_status(access) ==
                    (!strcmp(reply, "denied") ? ALLBLUE_ACCESS_DENIED : ALLBLUE_ACCESS_TIMEOUT));
                assert(allblue_access_result_endpoint(access) == NULL);
                allblue_access_result_free(access);
                continue;
            }
            assert(allblue_access_result_status(access) == ALLBLUE_ACCESS_READY);
            const allblue_endpoint_t *prepared = allblue_access_result_endpoint(access);
            assert(prepared && prepared->kind == ep.kind);
            const allblue_usb_open_opts_t *selected = prepared->options;
            assert(!strcmp(selected->device_id, row->id) && selected->android_fd == -1);
            assert(allblue_open_with_options(prepared, &options, &channel) == ALLBLUE_OK);
            allblue_access_result_free(access);
            receipt(channel, 'A');
            assert(allblue_open_with_options(&ep, &options, &channel) == ALLBLUE_ERR_NOT_FOUND && !channel);
        } else {
            assert(!strcmp(row->id, "attachment-b"));
            options.interactive = 1;
            assert(allblue_open_with_options(&ep, &options, &channel) == ALLBLUE_OK);
            receipt(channel, 'B');
        }
    }
    allblue_devices_free(rows, count);
}
