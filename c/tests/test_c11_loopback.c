#include "../examples/loopback_driver.h"
#include <assert.h>
#include <string.h>
#include <stdatomic.h>
#include <time.h>

static void watch(const uint8_t *bytes, size_t n, void *ctx) {
    assert(bytes != NULL);
    atomic_fetch_add((atomic_size_t *)ctx, n);
}
static void flow(const uint8_t *p, size_t n, int32_t *credits, int32_t *mtu, void *ctx) {
    assert(n == 1);
    ++*(int *)ctx;
    *credits = p[0];
    *mtu = 8;
}
static void discovery(void) {
    allblue_device_t *list = NULL;
    size_t count = 0;
    assert(allblue_devices(ALLBLUE_TRANSPORT_ALL, NULL, NULL, &list, &count) == ALLBLUE_OK);
    for (size_t i = 0; i < count; ++i) assert(list[i].id && list[i].struct_size == sizeof(*list));
    allblue_devices_free(list, count);
    allblue_discover_watcher_t *watcher = NULL;
    assert(allblue_discover_watcher_open(ALLBLUE_TRANSPORT_ALL, 8, NULL, NULL, &watcher) == ALLBLUE_OK);
    assert(allblue_discover_watcher_try_next(watcher, &list) == ALLBLUE_OK);
    allblue_devices_free(list, list ? 1 : 0);
    allblue_discover_watcher_close(watcher);
}

int main(void) {
    struct loopback_driver d = {0};
    allblue_custom_driver_vtable_t table = loopback_table(&d);
    allblue_channel_t *ch = NULL;
    table.struct_size = 0;
    assert(allblue_open_custom(&table, 0, 0, &ch) == ALLBLUE_ERR_INVALID_ARG && !ch);
    table.struct_size = sizeof(table);
    assert(allblue_open_custom(&table, 2048, ALLBLUE_WRITE_CHUNKED, &ch) == ALLBLUE_OK);
    int32_t kind = -1;
    assert(allblue_channel_disconnect_reason(ch, &kind) == ALLBLUE_OK && kind == ALLBLUE_DISCONNECT_NONE);
    uint8_t data[1024], buf[1024];
    for (size_t i = 0; i < sizeof(data); ++i) data[i] = (uint8_t)i;
    atomic_size_t watched = 0;
    uint64_t id;
    assert(allblue_channel_watch(ch, watch, &watched, &id) == ALLBLUE_OK);
    assert(allblue_channel_write(ch, data, 3, ALLBLUE_WRITE_SINGLE_PACKET) == ALLBLUE_OK);
    assert(allblue_channel_clear_read_buffer(ch) == ALLBLUE_OK);
    assert(allblue_channel_write(ch, data, sizeof(data), ALLBLUE_WRITE_CHUNKED) == ALLBLUE_OK);
    time_t start = time(NULL);
    while (atomic_load(&watched) < 1027 && time(NULL) - start < 3) { }
    assert(d.writes == 17 && atomic_load(&watched) == 1027);
    assert(allblue_channel_read_exact(ch, buf, sizeof(buf), 500) == ALLBLUE_OK);
    assert(memcmp(data, buf, sizeof(buf)) == 0);
    assert(allblue_channel_read_exact(ch, buf, 1, 50) == ALLBLUE_ERR_TIMEOUT);
    const uint8_t ivt_credit[] = {1, 2};
    allblue_custom_sink_push_flow_control(d.sink, ivt_credit, sizeof(ivt_credit));
    assert(allblue_channel_write(ch, data, 16, ALLBLUE_WRITE_IVT_FF03) == ALLBLUE_OK);

    int parsed = 0;
    allblue_custom_flow_t custom = {sizeof(custom), 0, 0, flow, &parsed};
    assert(allblue_channel_set_custom_flow(ch, &custom) == ALLBLUE_OK);
    allblue_custom_sink_push_flow_control(d.sink, (const uint8_t[]){2}, 1);
    assert(ALLBLUE_WRITE_CUSTOM_FLOW == 1000 && parsed == 1);
    assert(allblue_channel_write(ch, data, 16, ALLBLUE_WRITE_CUSTOM_FLOW) == ALLBLUE_OK);
    assert(allblue_channel_set_custom_flow(ch, NULL) == ALLBLUE_OK);
    allblue_custom_sink_push_flow_control(d.sink, data, 1);
    assert(parsed == 1);
    assert(allblue_channel_unwatch(ch, id) == ALLBLUE_OK);
    assert(allblue_custom_sink_disconnect(d.sink, -1) == ALLBLUE_ERR_INVALID_ARG);
    assert(allblue_custom_sink_disconnect(d.sink, ALLBLUE_DISCONNECT_DEVICE_REMOVED) == ALLBLUE_OK);
    assert(allblue_channel_close(ch) == ALLBLUE_OK);
    assert(allblue_channel_disconnect_reason(ch, &kind) == ALLBLUE_OK && kind == ALLBLUE_DISCONNECT_DEVICE_REMOVED);
    allblue_channel_free(ch);
    assert(d.destroyed == 1);
    discovery();
    return 0;
}
