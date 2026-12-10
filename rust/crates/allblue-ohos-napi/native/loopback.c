#include "sdk.h"

typedef struct {
    allblue_custom_sink_t *sink;
} Loopback;

static void bind_sink(void *data, allblue_custom_sink_t *sink) {
    Loopback *loopback = data;
    loopback->sink = sink;
    const uint8_t credits[] = {1, 64};
    allblue_custom_sink_push_flow_control(sink, credits, sizeof(credits));
}

static size_t mtu(void *data) { (void)data; return 64; }
static uint8_t ready(void *data) { (void)data; return 1; }

static allblue_status_t echo(void *data, const uint8_t *bytes, size_t count, size_t *sent) {
    Loopback *loopback = data;
    allblue_custom_sink_push_data(loopback->sink, bytes, count);
    const uint8_t credit[] = {1, 1};
    allblue_custom_sink_push_flow_control(loopback->sink, credit, sizeof(credit));
    *sent = count;
    return ALLBLUE_OK;
}

static void destroy(void *data) {
    Loopback *loopback = data;
    allblue_custom_sink_free(loopback->sink);
    free(loopback);
}

int ab_loopback(allblue_channel_t **out) {
    Loopback *loopback = calloc(1, sizeof(*loopback));
    if (!loopback) return ALLBLUE_ERR_INTERNAL;
    const allblue_custom_driver_vtable_t table = {
        sizeof(table), loopback, bind_sink, mtu, ready, echo, NULL, destroy,
    };
    return allblue_open_custom(&table, 1024 * 1024, ALLBLUE_WRITE_CHUNKED, out);
}

typedef struct {
    allblue_hid_input_sink_t *sink;
} HidLoopback;

static void bind_hid_sink(void *data, allblue_hid_input_sink_t *sink) {
    HidLoopback *loopback = data;
    loopback->sink = sink;
}

static int32_t echo_hid(void *data, uint8_t id, const uint8_t *bytes, size_t count, size_t *sent) {
    HidLoopback *loopback = data;
    *sent = 0;
    const int32_t status = allblue_hid_input_sink_push(loopback->sink, id, bytes, count);
    if (!status) *sent = count;
    return status;
}

static void destroy_hid(void *data) {
    HidLoopback *loopback = data;
    allblue_hid_input_sink_free(loopback->sink);
    free(loopback);
}

int ab_hid_loopback(allblue_hid_device_t **out) {
    HidLoopback *loopback = calloc(1, sizeof(*loopback));
    if (!loopback) return ALLBLUE_HID_ERR_INTERNAL;
    const allblue_hid_custom_vtable_t table = {
        sizeof(table), loopback, bind_hid_sink, echo_hid, NULL, NULL, destroy_hid,
    };
    return allblue_hid_open_custom(&table, out);
}
