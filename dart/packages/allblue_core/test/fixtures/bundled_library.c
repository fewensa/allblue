#include <stdint.h>
#include <stdlib.h>
#include <dart_native_api.h>

typedef struct {
    Dart_Port port;
    bool (*post)(Dart_Port, Dart_CObject *);
    void *handle;
    void (*release)(void *);
} FixturePort;

void *allblue_dart_open(Dart_Port port, bool (*post)(Dart_Port, Dart_CObject *), uintptr_t name) {
    (void)name;
    FixturePort *target = calloc(1, sizeof(*target));
    if (target) {
        target->port = port;
        target->post = post;
    }
    return target;
}

void fixture_own(void *context, void *handle, void (*release)(void *)) {
    FixturePort *target = context;
    target->handle = handle;
    target->release = release;
}

void allblue_dart_close(FixturePort *target) {
    if (target->release) target->release(target->handle);
    free(target);
}

void allblue_dart_bell(void *context) {
    FixturePort *target = context;
    Dart_CObject value = {.type = Dart_CObject_kInt64, .value.as_int64 = 1};
    if (!target->post(target->port, &value)) return;
}

uint32_t allblue_abi_version(void) { return 1; }
const char *allblue_version_string(void) { return "bundled core fixture"; }
const char *allblue_last_error_message(void) { return ""; }
uint32_t allblue_supported_transports(void) { return (1u << 1) | (1u << 5); }

// The loader resolves its binding table eagerly. Only the ABI, version and
// capabilities entry points are implemented here.
#define STUB(name) void allblue_##name(void) {}
STUB(channel_set_custom_flow)
STUB(channel_write)
STUB(channel_read)
STUB(channel_read_exact)
STUB(channel_try_read)
STUB(channel_clear_read_buffer)
STUB(channel_state)
STUB(channel_max_packet_size)
STUB(channel_close)
STUB(channel_free)
STUB(open_custom)
STUB(custom_sink_push_data)
STUB(custom_sink_push_flow_control)
STUB(custom_sink_notify_write_ready)
STUB(custom_sink_notify_state)
STUB(custom_sink_free)
STUB(channel_watch)
STUB(channel_watch_state)
STUB(channel_unwatch)
STUB(watcher_open)
STUB(watcher_try_read)
STUB(watcher_close)
STUB(devices)
STUB(devices_free)
STUB(discover)
STUB(open_ble)
STUB(open_classic)
STUB(open_usb)
STUB(open_serial)
