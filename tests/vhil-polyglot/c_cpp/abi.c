#define _POSIX_C_SOURCE 200809L
#include <allblue/allblue.h>
#include <allblue/allblue_hid.h>
#include <assert.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static void watch_exact(allblue_watcher_t *watch, uint8_t *bytes, size_t size) {
    const struct timespec tick = {.tv_nsec = 1000000};
    for (size_t total = 0; total < size;) {
        size_t count = 0;
        assert(allblue_watcher_try_read(watch, bytes + total, size - total, &count) == ALLBLUE_OK);
        if (!count) nanosleep(&tick, NULL);
        total += count;
    }
}

static void flow(const uint8_t *bytes, size_t n, int32_t *credits, int32_t *mtu, void *ctx) {
    (void)bytes; (void)n; (void)ctx;
    *credits = 0;
    *mtu = 0;
}

void c11_serial(void) {
    assert(allblue_abi_version() == ALLBLUE_ABI_VERSION && ALLBLUE_WRITE_CUSTOM_FLOW == 1000);
    allblue_serial_open_opts_t port = {
        .struct_size = sizeof(port), .path = getenv("VHIL_PTY_PATH"), .baud_rate = 115200,
        .data_bits = 8, .stop_bits = 1, .android_fd = -1
    };
    allblue_channel_t *ch = NULL;
    assert(allblue_open_serial(&port, &ch) == ALLBLUE_OK);
    allblue_watcher_t *watch = NULL;
    assert(allblue_watcher_open(ch, 1024, NULL, NULL, &watch) == ALLBLUE_OK);
    uint8_t data[256], reply[256], marker = 0xa5;
    assert(allblue_channel_write(ch, &marker, 1, ALLBLUE_WRITE_DEFAULT) == ALLBLUE_OK);
    watch_exact(watch, reply, 1);
    assert(reply[0] == marker);
    assert(allblue_channel_clear_read_buffer(ch) == ALLBLUE_OK);
    size_t count = 1;
    assert(allblue_channel_try_read(ch, reply, 1, &count) == ALLBLUE_OK && count == 0);
    allblue_custom_flow_t custom = {sizeof(custom), 256, 64, flow, NULL};
    assert(allblue_channel_set_custom_flow(ch, &custom) == ALLBLUE_OK);
    for (size_t i = 0; i < sizeof(data); ++i) data[i] = (uint8_t)i;
    assert(allblue_channel_write(ch, data, sizeof(data), ALLBLUE_WRITE_CUSTOM_FLOW) == ALLBLUE_OK);
    assert(allblue_channel_read_exact(ch, reply, sizeof(reply), 5000) == ALLBLUE_OK);
    assert(memcmp(data, reply, sizeof(data)) == 0);
    watch_exact(watch, reply, sizeof(reply));
    assert(memcmp(data, reply, sizeof(data)) == 0);
    allblue_watcher_close(watch);
    assert(allblue_channel_close(ch) == ALLBLUE_OK);
    allblue_channel_free(ch);
}

void c11_classic(void) {
    const char *selected = getenv("VHIL_RFCOMM_CHANNEL");
    allblue_classic_open_opts_t endpoint = {
        .struct_size = sizeof(endpoint), .device_id = getenv("VHIL_SPP_ADDR"),
        .rfcomm_channel = selected ? (uint8_t)strtoul(selected, NULL, 10) : 0
    };
    allblue_channel_t *ch = NULL;
    assert(allblue_open_classic(&endpoint, &ch) == ALLBLUE_OK);
    const uint8_t bytes[] = {0, 83, 255};
    uint8_t reply[sizeof(bytes)];
    assert(allblue_channel_write(ch, bytes, sizeof(bytes), ALLBLUE_WRITE_DEFAULT) == ALLBLUE_OK);
    assert(allblue_channel_read_exact(ch, reply, sizeof(reply), 5000) == ALLBLUE_OK);
    assert(memcmp(bytes, reply, sizeof(bytes)) == 0);
    assert(allblue_channel_close(ch) == ALLBLUE_OK);
    allblue_channel_free(ch);
}
