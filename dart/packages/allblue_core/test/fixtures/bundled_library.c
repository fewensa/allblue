#include <stdint.h>

uint32_t allblue_abi_version(void) { return 1; }
const char *allblue_version_string(void) { return "bundled core fixture"; }
const char *allblue_last_error_message(void) { return ""; }
uint32_t allblue_supported_transports(void) { return (1u << 1) | (1u << 5); }

// The loader resolves its binding table eagerly. Only the ABI, version and
// capabilities entry points are called by this fixture.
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
STUB(discover_watcher_open)
STUB(discover_watcher_try_next)
STUB(discover_watcher_close)
STUB(devices)
STUB(devices_free)
STUB(discover)
STUB(discover_stop)
STUB(open_ble)
STUB(open_classic)
STUB(open_usb)
STUB(open_serial)
