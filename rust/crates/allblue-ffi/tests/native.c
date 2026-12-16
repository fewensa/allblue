#define _POSIX_C_SOURCE 200809L
#include "allblue/allblue.h"
#include <assert.h>
#include <string.h>

#if defined(__linux__) && defined(HAS_SERIAL)
#include <poll.h>
#include <pty.h>
#include <time.h>
#include <unistd.h>

static void serial_pty(void) {
    int master, slave;
    char path[128];
    assert(openpty(&master, &slave, path, NULL, NULL) == 0);
    allblue_serial_open_opts_t opts = {
        .struct_size = sizeof(opts), .path = path, .baud_rate = 9600, .android_fd = -1
    };
    allblue_channel_t *channel;
    assert(allblue_open_serial(&opts, &channel) == ALLBLUE_OK);
    close(slave);
    allblue_watcher_t *watcher;
    assert(allblue_watcher_open(channel, 4, NULL, NULL, &watcher) == ALLBLUE_OK);
    uint8_t byte = 0;
    assert(allblue_channel_write(channel, (const uint8_t *)"x", 1, ALLBLUE_WRITE_DEFAULT) == ALLBLUE_OK);
    struct pollfd ready = {.fd = master, .events = POLLIN};
    assert(poll(&ready, 1, 2000) == 1 && read(master, &byte, 1) == 1 && byte == 'x');
    assert(write(master, "y", 1) == 1);
    assert(allblue_channel_read_exact(channel, &byte, 1, 2000) == ALLBLUE_OK && byte == 'y');
    size_t count = 0;
    for (int i = 0; i < 2000 && !count; ++i) {
        assert(allblue_watcher_try_read(watcher, &byte, 1, &count) == ALLBLUE_OK);
        if (!count) nanosleep(&(struct timespec){.tv_nsec = 1000000}, NULL);
    }
    assert(count == 1 && byte == 'y');
    allblue_watcher_close(watcher);
    assert(allblue_channel_close(channel) == ALLBLUE_OK);
    allblue_channel_free(channel);
    close(master);
}
#endif

#define CHECK_OPTIONS(name, opts, expected) do { \
    assert(allblue_open_##name(NULL, &channel) == ALLBLUE_ERR_INVALID_ARG && !channel); \
    assert(allblue_open_##name(&(opts), NULL) == ALLBLUE_ERR_INVALID_ARG); \
    (opts).struct_size = offsetof(allblue_##name##_open_opts_t, ring_capacity) + sizeof(size_t) - 1; \
    assert(allblue_open_##name(&(opts), &channel) == ALLBLUE_ERR_INVALID_ARG && !channel); \
    assert(strlen(allblue_last_error_message()) > 0); \
    (opts).struct_size = sizeof(opts); \
    assert(allblue_open_##name(&(opts), &channel) == (expected) && !channel); \
} while (0)

void test_native(void) {
    allblue_ble_observer_t *observer = NULL;
    int32_t state = -1;
    assert(allblue_ble_watch_adapter_state(NULL) == ALLBLUE_ERR_INVALID_ARG);
    assert(allblue_ble_watch_adapter_state(&observer) == ALLBLUE_OK && observer);
    allblue_ble_observer_cancel(observer);
    allblue_ble_observer_cancel(observer);
    assert(allblue_ble_adapter_state_next(observer, 0, &state) == ALLBLUE_ERR_CANCELLED);
    assert(state == -1);
    allblue_ble_observer_free(observer);

    allblue_channel_t *channel;
    allblue_ble_open_opts_t ble = {.device_id = "test", .profile = 99};
    allblue_classic_open_opts_t classic = {.device_id = "test", .spp_uuid = "invalid"};
    allblue_usb_open_opts_t usb = {.backend = 99, .android_fd = -1};
    allblue_serial_open_opts_t serial = {.data_bits = 9, .android_fd = -1};
#ifdef HAS_BLE
    CHECK_OPTIONS(ble, ble, ALLBLUE_ERR_INVALID_ARG);
    ble.profile = ALLBLUE_BLE_PROFILE_CUSTOM;
    ble.service_uuid = "1234";
    ble.write_uuid = "5678";
    ble.write_mode = ALLBLUE_WRITE_CUSTOM_FLOW;
    assert(allblue_open_ble(&ble, &channel) == ALLBLUE_ERR_INVALID_ARG);
    assert(strstr(allblue_last_error_message(), "custom flow"));
#else
    CHECK_OPTIONS(ble, ble, ALLBLUE_ERR_UNSUPPORTED);
#endif
#ifdef HAS_CLASSIC
    CHECK_OPTIONS(classic, classic, ALLBLUE_ERR_INVALID_ARG);
#else
    CHECK_OPTIONS(classic, classic, ALLBLUE_ERR_UNSUPPORTED);
#endif
#ifdef HAS_USB
    CHECK_OPTIONS(usb, usb, ALLBLUE_ERR_INVALID_ARG);
#else
    CHECK_OPTIONS(usb, usb, ALLBLUE_ERR_UNSUPPORTED);
#endif
#ifdef HAS_SERIAL
    CHECK_OPTIONS(serial, serial, ALLBLUE_ERR_INVALID_ARG);
#else
    CHECK_OPTIONS(serial, serial, ALLBLUE_ERR_UNSUPPORTED);
#endif
#if defined(__linux__) && defined(HAS_SERIAL)
    serial_pty();
#endif
}
