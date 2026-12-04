#include <allblue/allblue_hid.h>
#include <assert.h>

struct fixture {
    allblue_hid_input_sink_t *sink;
    unsigned calls;
    unsigned destroys;
};

static void bind_input(void *ctx, allblue_hid_input_sink_t *sink) {
    ((struct fixture *)ctx)->sink = sink;
}

static int32_t write_output(void *ctx, uint8_t id, const uint8_t *data, size_t len, size_t *written) {
    struct fixture *f = ctx;
    ++f->calls;
    assert(len == 3 && data[0] == 42 && data[1] == 0 && data[2] == 99);
    assert(id == 0 || id == 91);
    *written = id == 0 ? 1 : len;
    return id == 0 ? ALLBLUE_HID_ERR_IO : ALLBLUE_HID_OK;
}

static void destroy(void *ctx) {
    struct fixture *f = ctx;
    allblue_hid_input_sink_free(f->sink);
    ++f->destroys;
}

static void submitted(void *ctx) {
    ++*(unsigned *)ctx;
}

int main(void) {
    struct fixture f = {0};
    allblue_hid_custom_vtable_t vt = {sizeof(vt), &f, bind_input, write_output, NULL, NULL, destroy};
    allblue_hid_device_t *dev = NULL;
    allblue_hid_prepared_write_t *ticket = NULL;
    allblue_hid_write_report_t report = {0};
    report.struct_size = sizeof(report);
    const uint8_t data[] = {42, 0, 99};
    unsigned submissions = 0;
    assert(allblue_hid_open_custom(&vt, &dev) == ALLBLUE_HID_OK);
    assert(allblue_hid_prepare_output_write(dev, &ticket) == ALLBLUE_HID_OK);
    assert(allblue_hid_cancel_writes(dev) == ALLBLUE_HID_OK);
    assert(allblue_hid_prepared_output_write_report(ticket, 12, data, 3, submitted, &submissions, &report) == ALLBLUE_HID_OK);
    assert(report.outcome == ALLBLUE_HID_WRITE_CANCELLED && report.status == ALLBLUE_HID_ERR_CANCELLED);
    assert(report.confirmed_bytes == 0 && report.unsubmitted_bytes == 3 && report.submitted_unknown_bytes == 0);
    assert(f.calls == 0);
    assert(allblue_hid_prepared_output_write_report(ticket, 12, data, 3, NULL, NULL, &report) == ALLBLUE_HID_ERR_INVALID_ARG);
    allblue_hid_prepared_write_free(ticket);

    assert(allblue_hid_prepare_output_write(dev, &ticket) == ALLBLUE_HID_OK);
    assert(allblue_hid_prepared_output_write_report(ticket, 0, data, 3, submitted, &submissions, &report) == ALLBLUE_HID_OK);
    assert(report.outcome == ALLBLUE_HID_WRITE_FAILURE && report.status == ALLBLUE_HID_ERR_IO);
    assert(report.confirmed_bytes == 1 && report.submitted_unknown_bytes == SIZE_MAX && report.unsubmitted_bytes == 0);
    allblue_hid_prepared_write_free(ticket);

    assert(allblue_hid_prepare_output_write(dev, &ticket) == ALLBLUE_HID_OK);
    assert(allblue_hid_prepared_output_write_report(ticket, 91, data, 3, submitted, &submissions, &report) == ALLBLUE_HID_OK);
    assert(report.outcome == ALLBLUE_HID_WRITE_SUCCESS && report.confirmation == ALLBLUE_HID_WRITE_DRIVER_ACCEPTED);
    assert(report.confirmed_bytes == 3 && report.unsubmitted_bytes == 0 && report.submitted_unknown_bytes == 0);
    assert(!report.observes_submission && submissions == 0 && f.calls == 2);
    allblue_hid_prepared_write_free(ticket);

    assert(allblue_hid_prepare_output_write(dev, &ticket) == ALLBLUE_HID_OK);
    assert(allblue_hid_close(dev) == ALLBLUE_HID_OK);
    allblue_hid_free(dev);
    assert(allblue_hid_prepared_output_write_report(ticket, 91, data, 3, NULL, NULL, &report) == ALLBLUE_HID_OK);
    assert(report.status == ALLBLUE_HID_ERR_DISCONNECTED && report.unsubmitted_bytes == 3);
    allblue_hid_prepared_write_free(ticket);
    assert(f.calls == 2 && f.destroys == 1);
    return 0;
}
