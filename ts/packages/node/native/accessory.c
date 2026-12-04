#include "common.h"

typedef struct {
    Api api;
    allblue_accessory_watcher *watch;
} Accessory;

static const napi_type_tag tag = {UINT64_C(0xe61b663a11af8b8b), UINT64_C(0x84bca7e2739fdca1)};

static void release(Accessory *token) {
    if (token->watch) token->api.allblue_classic_accessory_free(token->watch);
    token->watch = NULL;
}

static void finalize(napi_env env, void *data, void *hint) {
    (void)env; (void)hint;
    release(data);
    free(data);
}

typedef struct {
    Accessory token;
    napi_async_work work;
    napi_deferred promise;
    uint32_t timeout;
    bool watch;
    int status;
    char diagnostic[512];
} Start;

static void start_work(napi_env env, void *data) {
    (void)env;
    Start *job = data;
    Api *api = &job->token.api;
    if (job->watch && api->allblue_classic_watch_accessories &&
            api->allblue_classic_accessory_next && api->allblue_classic_accessory_free) {
        job->status = api->allblue_classic_watch_accessories(&job->token.watch);
    } else if (!job->watch && api->allblue_classic_show_accessory_picker) {
        job->status = api->allblue_classic_show_accessory_picker(job->timeout);
    } else {
        job->status = ALLBLUE_ERR_UNSUPPORTED;
        snprintf(job->diagnostic, sizeof(job->diagnostic), "Native library lacks accessory operations");
        return;
    }
    if (job->status) snprintf(job->diagnostic, sizeof(job->diagnostic), "%s", api->allblue_last_error_message());
}

static void started(napi_env env, napi_status status, void *data) {
    Start *job = data;
    napi_value value;
    napi_get_undefined(env, &value);
    napi_delete_async_work(env, job->work);
    if (status != napi_ok && !job->status) job->status = ALLBLUE_ERR_CANCELLED;
    if (job->status) {
        napi_reject_deferred(env, job->promise, js_error(env, job->status, job->diagnostic));
    } else if (job->watch) {
        if (napi_create_external(env, &job->token, finalize, NULL, &value) == napi_ok) {
            // token is the first field; the external now owns the allocation.
            if (napi_type_tag_object(env, value, &tag) == napi_ok) {
                napi_resolve_deferred(env, job->promise, value);
            } else {
                napi_reject_deferred(env, job->promise, js_error(env, -10, "Cannot tag accessory handle"));
            }
            return;
        }
        napi_reject_deferred(env, job->promise, js_error(env, -10, "Cannot allocate accessory handle"));
    } else {
        napi_resolve_deferred(env, job->promise, value);
    }
    release(&job->token);
    free(job);
}

napi_value accessory_start(napi_env env, napi_callback_info info) {
    napi_value args[2], promise, label;
    void *ctx;
    int64_t timeout;
    bool watch;
    if (!get_args(env, info, 2, args, &ctx)) return NULL;
    if (napi_get_value_bool(env, args[0], &watch) != napi_ok) return fail(env, "Expected accessory operation");
    if (!number(env, args[1], watch ? 0 : 1, UINT32_MAX, &timeout)) return NULL;
    Binding *binding = ctx;
    if (!binding->loaded) return fail(env, "Library not loaded");
    Start *job = calloc(1, sizeof(*job));
    if (!job) return fail(env, "Out of memory");
    job->token.api = binding->api;
    job->watch = watch;
    job->timeout = (uint32_t)timeout;
    if (napi_create_promise(env, &job->promise, &promise) != napi_ok ||
            napi_create_string_utf8(env, "MFi accessory", NAPI_AUTO_LENGTH, &label) != napi_ok ||
            napi_create_async_work(env, NULL, label, start_work, started, job, &job->work) != napi_ok ||
            napi_queue_async_work(env, job->work) != napi_ok) {
        if (job->work) napi_delete_async_work(env, job->work);
        free(job);
        return fail(env, "Cannot schedule accessory operation");
    }
    return promise;
}

static Accessory *argument(napi_env env, napi_callback_info info) {
    napi_value value;
    bool matches = false;
    void *ptr = NULL;
    if (!get_args(env, info, 1, &value, NULL)) return NULL;
    if (napi_check_object_type_tag(env, value, &tag, &matches) != napi_ok || !matches ||
            napi_get_value_external(env, value, &ptr) != napi_ok || !ptr) {
        fail(env, "Expected an accessory watcher");
        return NULL;
    }
    return ptr;
}

napi_value accessory_next(napi_env env, napi_callback_info info) {
    Accessory *token = argument(env, info);
    if (!token) return NULL;
    napi_value value;
    napi_get_null(env, &value);
    if (!token->watch) return value;
    uint8_t attached = 0;
    allblue_device_t *raw = NULL;
    int status = token->api.allblue_classic_accessory_next(token->watch, 0, &attached, &raw);
    if (status) {
        napi_throw(env, js_error(env, status, token->api.allblue_last_error_message()));
        return NULL;
    }
    if (raw) {
        napi_value flag;
        napi_create_object(env, &value);
        napi_get_boolean(env, attached != 0, &flag);
        napi_set_named_property(env, value, "attached", flag);
        napi_set_named_property(env, value, "device", device_value(env, raw));
        token->api.allblue_devices_free(raw, 1);
    }
    return value;
}

napi_value accessory_close(napi_env env, napi_callback_info info) {
    Accessory *token = argument(env, info);
    if (!token) return NULL;
    release(token);
    napi_value result;
    napi_get_undefined(env, &result);
    return result;
}
