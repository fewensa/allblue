#include "common.h"

typedef struct {
    allblue_open_control_t *control;
    void (*release)(allblue_open_control_t *);
    void (*cancel)(const allblue_open_control_t *);
} OpenToken;
static const napi_type_tag open_tag = { UINT64_C(0x719f59a03b474328), UINT64_C(0x81d8bb7c0b8d0588) };
static void destroy_token(napi_env env, void *data, void *hint) {
    (void)env; (void)hint;
    OpenToken *t = data;
    t->release(t->control);
    free(t);
}
static OpenToken *token_arg(napi_env env, napi_value obj) {
    void *raw;
    bool matches = false;
    if (!obj || napi_check_object_type_tag(env, obj, &open_tag, &matches) != napi_ok ||
        !matches || napi_get_value_external(env, obj, &raw) != napi_ok) {
        fail(env, "Invalid open control");
        return NULL;
    }
    return raw;
}
napi_value open_token(napi_env env, napi_callback_info info) {
    napi_value arg, result;
    void *ctx;
    if (!get_args(env, info, 1, &arg, &ctx)) return NULL;
    Api *api = &((Binding *)ctx)->api;
    if (!api->allblue_open_with_options || !api->allblue_open_control_new ||
        !api->allblue_open_control_cancel || !api->allblue_open_control_free) {
        napi_get_undefined(env, &result);
        return result;
    }
    napi_valuetype type;
    napi_typeof(env, arg, &type);
    allblue_open_retry_t retry = { .struct_size = sizeof(retry) };
    if (type != napi_null) {
        int64_t attempts, delay, timeout;
        if (!number(env, property(env, arg, "maxAttempts"), 1, UINT32_MAX, &attempts) ||
            !number(env, property(env, arg, "delayMs"), 0, UINT32_MAX, &delay) ||
            !number(env, property(env, arg, "timeoutMs"), 1, UINT32_MAX, &timeout)) return NULL;
        retry.max_attempts = (uint32_t)attempts;
        retry.delay_ms = (uint32_t)delay;
        retry.timeout_ms = (uint32_t)timeout;
    }
    OpenToken *t = calloc(1, sizeof(*t));
    if (!t) return fail(env, "Cannot allocate open control");
    int status = api->allblue_open_control_new(type == napi_null ? NULL : &retry, &t->control);
    if (status) { free(t); napi_throw(env, js_error(env, status, api->allblue_last_error_message())); return NULL; }
    t->release = api->allblue_open_control_free;
    t->cancel = api->allblue_open_control_cancel;
    if (napi_create_external(env, t, destroy_token, NULL, &result) != napi_ok) {
        destroy_token(env, t, NULL); return fail(env, "Cannot retain open control");
    }
    napi_type_tag_object(env, result, &open_tag);
    return result;
}
napi_value cancel_open(napi_env env, napi_callback_info info) {
    napi_value arg;
    if (!get_args(env, info, 1, &arg, NULL)) return NULL;
    OpenToken *t = token_arg(env, arg);
    if (t) t->cancel(t->control);
    return NULL;
}
int retain_open_control(napi_env env, napi_value token, napi_ref *ref, const allblue_open_control_t **control) {
    OpenToken *t = token_arg(env, token);
    if (!t || napi_create_reference(env, token, 1, ref) != napi_ok) return 0;
    *control = t->control;
    return 1;
}
int prepare_open_control(napi_env env, Job *j, napi_value endpoint) {
    napi_value token = property(env, endpoint, "openControl");
    if (!token) return 1;
    if (!retain_open_control(env, token, &j->open_token, &j->open_control)) return 0;
    napi_value interactive = property(env, endpoint, "interactive");
    return !interactive || napi_get_value_bool(env, interactive, &j->interactive) == napi_ok;
}
allblue_endpoint_t job_endpoint(const Job *j) {
    // Every member starts at the same address; mode identifies the versioned structure.
    int kind = j->mode == ALLBLUE_TRANSPORT_NET && j->udp ? 6 : j->mode;
    return (allblue_endpoint_t){ sizeof(allblue_endpoint_t), kind, &j->endpoint };
}
int open_controlled_channel(Job *j) {
    allblue_endpoint_t target = job_endpoint(j);
    allblue_open_options_t opts = { sizeof(opts), j->interactive, j->open_control };
    return j->api.allblue_open_with_options(&target, &opts, &j->channel->raw);
}
