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
