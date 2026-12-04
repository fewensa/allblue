#include "common.h"

typedef struct {
    allblue_hid_open_control_t *control;
    void (*release)(allblue_hid_open_control_t *);
    void (*cancel)(const allblue_hid_open_control_t *);
} OpenToken;

static const napi_type_tag tag = { UINT64_C(0xbacd824fe13267e9), UINT64_C(0x9ca85bbdec90bbc2) };

static OpenToken *argument(napi_env env, napi_value value) {
    bool tagged = false;
    void *raw;
    if (napi_check_object_type_tag(env, value, &tag, &tagged) != napi_ok || !tagged ||
            napi_get_value_external(env, value, &raw) != napi_ok) {
        hid_fail(env, "Invalid HID open control");
        return NULL;
    }
    return raw;
}

static void finalize(napi_env env, void *data, void *hint) {
    (void)env; (void)hint;
    OpenToken *token = data;
    token->release(token->control);
    free(token);
}

napi_value hid_open_token(napi_env env, napi_callback_info info) {
    napi_value args[3], value;
    void *ctx;
    int64_t attempts, delay, timeout;
    if (!hid_get_args(env, info, 3, args, &ctx) ||
        !hid_number(env, args[0], 0, UINT32_MAX, &attempts) ||
        !hid_number(env, args[1], 0, UINT32_MAX, &delay) ||
        !hid_number(env, args[2], attempts ? 1 : 0, UINT32_MAX, &timeout)) return NULL;
    HidSymbols *api = &((HidBinding *)ctx)->api;
    if (!api->allblue_hid_open_control_new || !api->allblue_hid_open_control_cancel ||
        !api->allblue_hid_open_control_free || !api->allblue_hid_open_with_control) {
        napi_get_undefined(env, &value);
        return value;
    }

    OpenToken *token = calloc(1, sizeof(*token));
    if (!token) return hid_fail(env, "Cannot allocate HID open control");
    token->release = api->allblue_hid_open_control_free;
    token->cancel = api->allblue_hid_open_control_cancel;
    allblue_hid_open_retry_t retry = {sizeof(retry), (uint32_t)attempts, (uint32_t)delay, (uint32_t)timeout};
    int status = api->allblue_hid_open_control_new(attempts ? &retry : NULL, &token->control);
    if (status) {
        free(token);
        napi_throw(env, hid_js_error(env, status, api->allblue_hid_last_error_message()));
        return NULL;
    }
    if (napi_create_external(env, token, finalize, NULL, &value) != napi_ok) {
        finalize(env, token, NULL);
        return hid_fail(env, "Cannot retain HID open control");
    }
    if (napi_type_tag_object(env, value, &tag) != napi_ok) return hid_fail(env, "Cannot tag HID open control");
    return value;
}

napi_value hid_cancel_open(napi_env env, napi_callback_info info) {
    napi_value arg;
    if (!hid_get_args(env, info, 1, &arg, NULL)) return NULL;
    OpenToken *token = argument(env, arg);
    if (token) token->cancel(token->control);
    return NULL;
}

int hid_prepare_open_control(napi_env env, HidJob *job, napi_value value) {
    napi_valuetype type;
    if (napi_typeof(env, value, &type) != napi_ok) return 0;
    if (type == napi_number || type == napi_undefined) return 1;
    OpenToken *token = argument(env, value);
    if (!token || napi_create_reference(env, value, 1, &job->open_token) != napi_ok) return 0;
    job->open_control = token->control;
    return 1;
}
