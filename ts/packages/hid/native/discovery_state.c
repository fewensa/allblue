#include "common.h"

typedef struct {
    HidSymbols api;
    allblue_hid_discovery_state_watcher_t *watch;
} DiscoveryState;

static const napi_type_tag tag = { UINT64_C(0xeed159e47803ba27), UINT64_C(0x8693ee33f483201d) };

static napi_value error(napi_env env, int status, const char *why) {
    napi_throw(env, hid_js_error(env, status, why));
    return NULL;
}

static void close_state(DiscoveryState *state) {
    if (!state->watch) return;
    state->api.allblue_hid_discovery_state_stop(state->watch);
    state->api.allblue_hid_discovery_state_free(state->watch);
    state->watch = NULL;
}

static void finalize(napi_env env, void *data, void *hint) {
    (void)env; (void)hint;
    close_state(data);
    free(data);
}

napi_value hid_discovery_current(napi_env env, napi_callback_info info) {
    void *ctx;
    napi_value value;
    if (!hid_get_args(env, info, 0, NULL, &ctx)) return NULL;
    HidSymbols *api = &((HidBinding *)ctx)->api;
    if (!api->allblue_hid_is_discovering)
        return error(env, ALLBLUE_HID_ERR_UNSUPPORTED, "Native HID discovery state is unavailable");
    uint8_t active;
    int status = api->allblue_hid_is_discovering(&active);
    if (status) return error(env, status, api->allblue_hid_last_error_message());
    napi_get_boolean(env, active != 0, &value);
    return value;
}

napi_value hid_discovery_start(napi_env env, napi_callback_info info) {
    void *ctx;
    napi_value handle;
    if (!hid_get_args(env, info, 0, NULL, &ctx)) return NULL;
    HidSymbols *api = &((HidBinding *)ctx)->api;
    if (!api->allblue_hid_watch_discovery_state || !api->allblue_hid_discovery_state_next ||
        !api->allblue_hid_discovery_state_stop || !api->allblue_hid_discovery_state_free)
        return error(env, ALLBLUE_HID_ERR_UNSUPPORTED, "Native HID discovery observation is unavailable");

    DiscoveryState *state = calloc(1, sizeof(*state));
    if (!state) return hid_fail(env, "Cannot allocate HID discovery observer");
    state->api = *api;
    int status = api->allblue_hid_watch_discovery_state(&state->watch);
    if (status) {
        free(state);
        return error(env, status, api->allblue_hid_last_error_message());
    }
    if (napi_create_external(env, state, finalize, NULL, &handle) != napi_ok) {
        finalize(env, state, NULL);
        return hid_fail(env, "Cannot retain HID discovery observer");
    }
    if (napi_type_tag_object(env, handle, &tag) != napi_ok)
        return hid_fail(env, "Cannot tag HID discovery observer");
    return handle;
}

static DiscoveryState *argument(napi_env env, napi_callback_info info) {
    bool matches = false;
    void *data;
    napi_value handle;
    if (!hid_get_args(env, info, 1, &handle, NULL)) return NULL;
    if (napi_check_object_type_tag(env, handle, &tag, &matches) != napi_ok || !matches ||
            napi_get_value_external(env, handle, &data) != napi_ok) {
        hid_fail(env, "Expected HID discovery observer");
        return NULL;
    }
    return data;
}

napi_value hid_discovery_next(napi_env env, napi_callback_info info) {
    DiscoveryState *state = argument(env, info);
    if (!state) return NULL;
    napi_value value;
    int32_t active = -1;
    if (state->watch) {
        int status = state->api.allblue_hid_discovery_state_next(state->watch, 0, &active);
        if (status) return error(env, status, state->api.allblue_hid_last_error_message());
    }
    if (active < 0) napi_get_undefined(env, &value);
    else napi_get_boolean(env, active != 0, &value);
    return value;
}

napi_value hid_discovery_close(napi_env env, napi_callback_info info) {
    DiscoveryState *state = argument(env, info);
    if (state) close_state(state);
    return NULL;
}
