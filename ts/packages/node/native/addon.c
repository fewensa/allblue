#include "common.h"
#include <math.h>

napi_value fail(napi_env env, const char *text) {
    napi_throw_error(env, NULL, text);
    return NULL;
}
int get_args(napi_env env, napi_callback_info info, size_t want, napi_value *args, void **ctx) {
    size_t count = want;
    if (napi_get_cb_info(env, info, &count, args, NULL, ctx) != napi_ok || count != want) {
        fail(env, "Invalid native arguments");
        return 0;
    }
    return 1;
}
napi_value integer(napi_env env, int64_t value) {
    napi_value n = NULL;
    napi_create_int64(env, value, &n);
    return n;
}
int number(napi_env env, napi_value value, int64_t min, int64_t max, int64_t *result) {
    double n;
    if (!value || napi_get_value_double(env, value, &n) != napi_ok ||
        !isfinite(n) || n < (double)min || n > (double)max || n != (double)(int64_t)n) {
        fail(env, "Integer outside native range");
        return 0;
    }
    *result = (int64_t)n;
    return 1;
}
napi_value bytes(napi_env env, const uint8_t *data, size_t size) {
    napi_value buffer, view;
    void *ptr;
    if (napi_create_arraybuffer(env, size, &ptr, &buffer) != napi_ok) return NULL;
    if (size) memcpy(ptr, data, size);
    if (napi_create_typedarray(env, napi_uint8_array, size, buffer, 0, &view) != napi_ok) return NULL;
    return view;
}
napi_value js_error(napi_env env, int code, const char *message) {
    napi_value text, error;
    napi_create_string_utf8(env, message, NAPI_AUTO_LENGTH, &text);
    napi_create_error(env, NULL, text, &error);
    napi_set_named_property(env, error, "status", integer(env, code));
    return error;
}
napi_value property(napi_env env, napi_value obj, const char *key) {
    napi_value value;
    napi_valuetype type;
    if (napi_get_named_property(env, obj, key, &value) != napi_ok ||
        napi_typeof(env, value, &type) != napi_ok || type == napi_undefined) return NULL;
    return value;
}
char *string_copy(napi_env env, napi_value value) {
    size_t n;
    if (napi_get_value_string_utf8(env, value, NULL, 0, &n) != napi_ok) return NULL;
    char *s = malloc(n + 1);
    if (s && napi_get_value_string_utf8(env, value, s, n+1, &n) == napi_ok && strlen(s) == n) return s;
    free(s);
    return NULL;
}
// ABI v1 gained these optional operations after the original release.
static bool optional_symbol(const char *name) {
    return strcmp(name, "allblue_supported_transports") == 0 ||
        strcmp(name, "allblue_request_access") == 0 || strcmp(name, "allblue_access_status") == 0 ||
        strcmp(name, "allblue_request_access_with_pairing_dialog") == 0 ||
        strcmp(name, "allblue_pairing_prompt_free") == 0 ||
        strncmp(name, "allblue_pairing_dialog_", sizeof("allblue_pairing_dialog_") - 1) == 0 ||
        strncmp(name, "allblue_access_result_", sizeof("allblue_access_result_") - 1) == 0 ||
        strncmp(name, "allblue_classic_accessory_", sizeof("allblue_classic_accessory_") - 1) == 0 ||
        strcmp(name, "allblue_classic_watch_accessories") == 0 || strcmp(name, "allblue_classic_show_accessory_picker") == 0 ||
        strncmp(name, "allblue_open_control_", 21) == 0 ||
        strcmp(name, "allblue_open_prepared_with_control") == 0 || strcmp(name, "allblue_open_with_options") == 0 ||
        strcmp(name, "allblue_is_discovering") == 0 || strcmp(name, "allblue_watch_discovery_state") == 0 ||
        strncmp(name, "allblue_discovery_state_", 23) == 0 ||
        strncmp(name, "allblue_process_network_", 23) == 0 ||
        strcmp(name, "allblue_channel_watch_packets") == 0 ||
        strcmp(name, "allblue_channel_watch_packet_details") == 0 ||
        strcmp(name, "allblue_net_interfaces") == 0 ||
        strcmp(name, "allblue_net_accept_udp") == 0 ||
        strcmp(name, "allblue_channel_net_info") == 0 ||
        strcmp(name, "allblue_channel_terminal_error") == 0 ||
        strcmp(name, "allblue_channel_disconnect_reason") == 0 ||
        strcmp(name, "allblue_channel_disconnect_diagnostic") == 0 ||
        strcmp(name, "allblue_channel_prepare_write") == 0 ||
        strcmp(name, "allblue_channel_cancel_writes") == 0 ||
        strncmp(name, "allblue_prepared_write_", sizeof("allblue_prepared_write_") - 1) == 0 ||
        strcmp(name, "allblue_discover_classic") == 0 ||
        strcmp(name, "allblue_discover_watcher_open_with_access") == 0 ||
        strncmp(name, "allblue_ble_", sizeof("allblue_ble_")-1) == 0 ||
        strncmp(name, "allblue_device_ble_", sizeof("allblue_device_ble_")-1) == 0 ||
        strcmp(name, "allblue_net_service_instance_name") == 0 ||
        strcmp(name, "allblue_channel_write_report") == 0 ||
        strcmp(name, "allblue_open_tcp") == 0 || strcmp(name, "allblue_open_udp") == 0 ||
        strcmp(name, "allblue_discover_net") == 0 || strcmp(name, "allblue_discover_net_with_access") == 0 ||
        strncmp(name, "allblue_wifi_", 13) == 0;
}
static napi_value load(napi_env env, napi_callback_info info) {
    napi_value path, result;
    void *ctx;
    if (!get_args(env, info, 1, &path, &ctx)) return NULL;
    Binding *b = ctx;
    if (!b->loaded) {
        char *name = string_copy(env, path);
        if (!name) return fail(env, "Expected a library path");
        int status = uv_dlopen(name, &b->library);
        free(name);
        if (status) {
            fail(env, uv_dlerror(&b->library));
            uv_dlclose(&b->library);
            return NULL;
        }
        memset(&b->api, 0, sizeof(b->api));
#define LOAD(symbol) do { \
    void *address; \
    if (uv_dlsym(&b->library, #symbol, &address)) { \
        if (optional_symbol(#symbol)) break; \
        uv_dlclose(&b->library); return fail(env, "Missing " #symbol); \
    } \
    _Static_assert(sizeof(address) == sizeof(b->api.symbol), "Unsupported pointer size"); \
    memcpy(&b->api.symbol, &address, sizeof(address)); \
} while (0);
#include "symbols.inc"
#undef LOAD
        if (b->api.allblue_abi_version() != ALLBLUE_ABI_VERSION) {
            uv_dlclose(&b->library);
            return fail(env, "Incompatible ALLBlue ABI");
        }
        b->loaded = 1;
    }
    napi_get_undefined(env, &result);
    return result;
}
static napi_value supported_transports(napi_env env, napi_callback_info info) {
    void *ctx;
    if (!get_args(env, info, 0, NULL, &ctx)) return NULL;
    Binding *b = ctx;
    return integer(env, b->loaded && b->api.allblue_supported_transports
        ? b->api.allblue_supported_transports() : 0);
}

static const napi_type_tag channel_tag = { UINT64_C(0x24b97ac31ea26f40), UINT64_C(0xb67579b04e8bf1ea) };
Channel *channel_arg(napi_env env, napi_value value) {
    bool match = false;
    void *ptr = NULL;
    if (napi_check_object_type_tag(env, value, &channel_tag, &match) != napi_ok || !match ||
        napi_get_value_external(env, value, &ptr) != napi_ok || !ptr) {
        fail(env, "Expected a channel handle");
        return NULL;
    }
    return ptr;
}
void tag_channel(napi_env env, napi_value value) {
    napi_type_tag_object(env, value, &channel_tag);
}
static napi_value inspect(napi_env env, napi_callback_info info) {
    napi_value args[2];
    int64_t field;
    if (!get_args(env, info, 2, args, NULL) || !number(env, args[1], 0, 2, &field)) return NULL;
    Channel *c = channel_arg(env, args[0]);
    if (!c) return NULL;
    if (field == 2) {
        const int status = c->raw && c->api.allblue_channel_terminal_error
            ? c->api.allblue_channel_terminal_error(c->raw) : ALLBLUE_OK;
        if (status) { napi_throw(env, js_error(env, status, c->api.allblue_last_error_message())); return NULL; }
        return integer(env, 0);
    }
    if (!c->raw) return integer(env, field ? 0 : ALLBLUE_STATE_DISCONNECTED);
    return field ? integer(env, (int64_t)c->api.allblue_channel_max_packet_size(c->raw)) :
                   integer(env, c->api.allblue_channel_state(c->raw));
}
static void free_binding(napi_env env, void *data, void *hint) {
    (void)env; (void)hint;
    // Channel finalizers can run after environment instance data is finalized.
    // Keep successfully loaded driver code resident through process teardown.
    free(data);
}
NAPI_MODULE_INIT() {
    Binding *b = calloc(1, sizeof(*b));
    if (!b) return fail(env, "Out of memory");
    napi_add_finalizer(env, exports, b, free_binding, NULL, NULL);
#define METHOD(name, cb) {name, NULL, cb, NULL, NULL, NULL, napi_default, b}
    napi_property_descriptor methods[] = {
        METHOD("supportedTransports", supported_transports), METHOD("load", load), METHOD("run", run_job), METHOD("inspect", inspect),
        METHOD("disconnectReason", disconnect_reason), METHOD("cancelWrites", cancel_writes),
        METHOD("observe", observe), METHOD("stop", stop_observing),
        METHOD("bleListen", ble_listen), METHOD("bleStop", ble_stop),
        METHOD("netInfo", channel_net_info), METHOD("netInterfaces", net_interfaces),
        METHOD("acceptUdp", accept_udp),
        METHOD("accessoryStart", accessory_start), METHOD("accessoryNext", accessory_next), METHOD("accessoryClose", accessory_close),
        METHOD("pairingCreate", pairing_create), METHOD("pairingTake", pairing_take),
        METHOD("pairingReply", pairing_reply), METHOD("pairingCancel", pairing_cancel),
        METHOD("pairingClose", pairing_close),
        METHOD("startQueuedDiscovery", start_queued_discovery), METHOD("nextQueuedDiscovery", next_queued_discovery),
        METHOD("closeQueuedDiscovery", close_queued_discovery),
        METHOD("openToken", open_token), METHOD("cancelOpen", cancel_open),
        METHOD("discoveryCurrent", discovery_current), METHOD("discoveryObserve", discovery_observe),
        METHOD("discoveryStop", discovery_stop),
        METHOD("wifiToken", wifi_token), METHOD("wifiCancel", wifi_cancel),
        METHOD("wifiWatchState", wifi_watch_state), METHOD("wifiStateNext", wifi_state_next),
        METHOD("wifiStateStop", wifi_state_stop),
        METHOD("lock", lock_file),
    };
    napi_define_properties(env, exports, sizeof(methods)/sizeof(*methods), methods);
    return exports;
}
