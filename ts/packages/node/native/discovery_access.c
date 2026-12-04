#include "common.h"

typedef struct {
    Api api;
    allblue_discover_watcher_t *watcher;
    napi_async_work work;
    napi_deferred promise;
    napi_ref control_ref;
    const allblue_open_control_t *control;
    int32_t transport;
    int status;
    char diagnostic[512];
} QueuedDiscovery;

static const napi_type_tag tag = { UINT64_C(0xb72d9aac6239a8d1), UINT64_C(0x909a2788c62ada1f) };

static void close_watcher(QueuedDiscovery *q) {
    if (q->watcher) q->api.allblue_discover_watcher_close(q->watcher);
    q->watcher = NULL;
}

static void finalize(napi_env env, void *data, void *hint) {
    (void)env; (void)hint;
    close_watcher(data);
    free(data);
}

static void start_work(napi_env env, void *data) {
    (void)env;
    QueuedDiscovery *q = data;
    q->status = q->api.allblue_discover_watcher_open_with_access(q->transport, 256, 1,
        q->control, NULL, NULL, &q->watcher);
    if (q->status) {
        const char *why = q->api.allblue_last_error_message();
        snprintf(q->diagnostic, sizeof(q->diagnostic), "%s", why ? why : "Interactive discovery failed");
    }
}

static void started(napi_env env, napi_status status, void *data) {
    QueuedDiscovery *q = data;
    napi_delete_reference(env, q->control_ref);
    napi_delete_async_work(env, q->work);
    if (status != napi_ok && !q->status) q->status = ALLBLUE_ERR_CANCELLED;
    if (q->status) {
        napi_reject_deferred(env, q->promise, js_error(env, q->status, q->diagnostic));
    } else {
        napi_value token;
        if (napi_create_external(env, q, finalize, NULL, &token) == napi_ok) {
            if (napi_type_tag_object(env, token, &tag) == napi_ok)
                napi_resolve_deferred(env, q->promise, token);
            else
                napi_reject_deferred(env, q->promise, js_error(env, ALLBLUE_ERR_INTERNAL, "Cannot tag discovery"));
            return;
        }
        napi_reject_deferred(env, q->promise, js_error(env, ALLBLUE_ERR_INTERNAL, "Cannot retain discovery"));
    }
    close_watcher(q);
    free(q);
}

napi_value start_queued_discovery(napi_env env, napi_callback_info info) {
    napi_value args[2], promise, label;
    void *ctx;
    int64_t transport;
    if (!get_args(env, info, 2, args, &ctx) ||
        !number(env, args[0], ALLBLUE_TRANSPORT_ALL, ALLBLUE_TRANSPORT_SERIAL, &transport)) return NULL;
    Binding *b = ctx;
    if (!b->loaded) return fail(env, "Library not loaded");
    if (!b->api.allblue_discover_watcher_open_with_access) {
        napi_throw(env, js_error(env, ALLBLUE_ERR_UNSUPPORTED, "Native interactive discovery is unavailable"));
        return NULL;
    }
    QueuedDiscovery *q = calloc(1, sizeof(*q));
    if (!q) return fail(env, "Cannot allocate discovery");
    q->api = b->api;
    q->transport = (int32_t)transport;
    if (!retain_open_control(env, args[1], &q->control_ref, &q->control)) { free(q); return NULL; }
    napi_create_string_utf8(env, "ALLBlue interactive discovery", NAPI_AUTO_LENGTH, &label);
    if (napi_create_promise(env, &q->promise, &promise) != napi_ok ||
        napi_create_async_work(env, NULL, label, start_work, started, q, &q->work) != napi_ok ||
        napi_queue_async_work(env, q->work) != napi_ok) {
        if (q->work) napi_delete_async_work(env, q->work);
        napi_delete_reference(env, q->control_ref);
        free(q);
        return fail(env, "Cannot schedule interactive discovery");
    }
    return promise;
}

static QueuedDiscovery *argument(napi_env env, napi_callback_info info) {
    napi_value token;
    void *data;
    bool matches = false;
    if (!get_args(env, info, 1, &token, NULL)) return NULL;
    if (napi_check_object_type_tag(env, token, &tag, &matches) != napi_ok || !matches ||
            napi_get_value_external(env, token, &data) != napi_ok) {
        fail(env, "Invalid discovery handle");
        return NULL;
    }
    return data;
}

napi_value next_queued_discovery(napi_env env, napi_callback_info info) {
    QueuedDiscovery *q = argument(env, info);
    if (!q) return NULL;
    napi_value value;
    if (!q->watcher) { napi_get_null(env, &value); return value; }
    allblue_device_t *device = NULL;
    int status = q->api.allblue_discover_watcher_try_next(q->watcher, &device);
    if (status == ALLBLUE_ERR_DISCONNECTED) { napi_get_null(env, &value); return value; }
    if (status) {
        napi_throw(env, js_error(env, status, q->api.allblue_last_error_message()));
        return NULL;
    }
    if (!device) { napi_get_undefined(env, &value); return value; }
    value = device_value(env, device);
    Arena arena = {0};
    if (value) set_advertisement(env, value, copy_advertisement(&arena, &q->api, device));
    arena_free(&arena);
    q->api.allblue_devices_free(device, 1);
    return value;
}

napi_value close_queued_discovery(napi_env env, napi_callback_info info) {
    QueuedDiscovery *q = argument(env, info);
    if (q) close_watcher(q);
    return NULL;
}
