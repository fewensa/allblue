#include "common.h"

typedef struct {
    Api api;
    allblue_discovery_state_watcher_t *watch;
    uv_thread_t reader;
    napi_threadsafe_function notify;
    bool started;
} DiscoveryState;

static const napi_type_tag state_tag = { UINT64_C(0xb7eae6483fe1561a), UINT64_C(0x9b69b4ff6924572d) };

static void deliver_state(napi_env env, napi_value cb, void *ctx, void *data) {
    (void)ctx;
    if (!env || !cb) return;
    napi_value value, receiver;
    int32_t state = (int32_t)(intptr_t)data;
    if (state < 0) value = js_error(env, state, "Discovery state observation failed");
    else napi_get_boolean(env, state != 0, &value);
    napi_get_undefined(env, &receiver);
    napi_call_function(env, receiver, cb, 1, &value, NULL);
}

static void read_states(void *arg) {
    DiscoveryState *s = arg;
    for (;;) {
        int32_t value = -1;
        int status = s->api.allblue_discovery_state_next(s->watch, 1, &value);
        if (!status && value < 0) break;
        // An unbounded nonblocking TSFN lets the JS thread stop and join this reader safely.
        napi_status sent = napi_call_threadsafe_function(s->notify, (void *)(intptr_t)(status ? status : value), napi_tsfn_nonblocking);
        if (status || sent != napi_ok) break;
    }
}

static void stop_state(void *arg) {
    DiscoveryState *s = arg;
    if (s->watch) {
        s->api.allblue_discovery_state_stop(s->watch);
        if (s->started) uv_thread_join(&s->reader);
        s->api.allblue_discovery_state_free(s->watch);
        s->watch = NULL;
    }
    if (s->notify) {
        napi_release_threadsafe_function(s->notify, napi_tsfn_release);
        s->notify = NULL;
    }
}
static void free_state(napi_env env, void *arg, void *hint) {
    (void)hint;
    napi_remove_env_cleanup_hook(env, stop_state, arg);
    stop_state(arg);
    free(arg);
}
static napi_value state_error(napi_env env, int code, const char *why) {
    napi_throw(env, js_error(env, code, why));
    return NULL;
}
napi_value discovery_current(napi_env env, napi_callback_info info) {
    napi_value arg, result;
    void *ctx;
    int64_t kind;
    if (!get_args(env, info, 1, &arg, &ctx) || !number(env, arg, 0, 5, &kind)) return NULL;
    Api *api = &((Binding *)ctx)->api;
    if (!api->allblue_is_discovering) return state_error(env, ALLBLUE_ERR_UNSUPPORTED, "Native discovery state is unavailable");
    uint8_t active;
    int status = api->allblue_is_discovering((int32_t)kind, &active);
    if (status) return state_error(env, status, api->allblue_last_error_message());
    napi_get_boolean(env, active != 0, &result);
    return result;
}
napi_value discovery_observe(napi_env env, napi_callback_info info) {
    napi_value args[2], label, token;
    void *ctx;
    int64_t kind;
    if (!get_args(env, info, 2, args, &ctx) || !number(env, args[0], 0, 5, &kind)) return NULL;
    Api *api = &((Binding *)ctx)->api;
    if (!api->allblue_watch_discovery_state || !api->allblue_discovery_state_next ||
        !api->allblue_discovery_state_stop || !api->allblue_discovery_state_free)
        return state_error(env, ALLBLUE_ERR_UNSUPPORTED, "Native discovery observation is unavailable");
    DiscoveryState *s = calloc(1, sizeof(*s));
    if (!s) return fail(env, "Cannot allocate discovery observer");
    s->api = *api;
    int status = api->allblue_watch_discovery_state((int32_t)kind, &s->watch);
    if (status) { free(s); return state_error(env, status, api->allblue_last_error_message()); }
    napi_create_string_utf8(env, "ALLBlue discovery state", NAPI_AUTO_LENGTH, &label);
    if (napi_create_threadsafe_function(env, args[1], NULL, label, 0, 1, NULL, NULL, NULL,
            deliver_state, &s->notify) != napi_ok || uv_thread_create(&s->reader, read_states, s)) {
        stop_state(s); free(s); return fail(env, "Cannot start discovery observer");
    }
    s->started = true;
    if (napi_create_external(env, s, free_state, NULL, &token) != napi_ok) {
        stop_state(s); free(s); return fail(env, "Cannot retain discovery observer");
    }
    napi_type_tag_object(env, token, &state_tag);
    napi_add_env_cleanup_hook(env, stop_state, s);
    return token;
}
napi_value discovery_stop(napi_env env, napi_callback_info info) {
    napi_value token;
    void *arg;
    bool matches = false;
    if (!get_args(env, info, 1, &token, NULL)) return NULL;
    if (napi_check_object_type_tag(env, token, &state_tag, &matches) != napi_ok || !matches ||
        napi_get_value_external(env, token, &arg) != napi_ok) return fail(env, "Invalid discovery observer");
    stop_state(arg);
    return NULL;
}
