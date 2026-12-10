#include "sdk.h"
#include <math.h>
#include <string.h>

napi_value ab_int(napi_env env, int64_t value) {
    napi_value number = NULL;
    return napi_create_int64(env, value, &number) == napi_ok ? number : NULL;
}

napi_value ab_bool(napi_env env, bool value) {
    napi_value result = NULL;
    return napi_get_boolean(env, value, &result) == napi_ok ? result : NULL;
}

napi_value ab_undefined(napi_env env) {
    napi_value result = NULL;
    return napi_get_undefined(env, &result) == napi_ok ? result : NULL;
}

napi_value ab_text(napi_env env, const char *text, size_t length) {
    napi_value result = NULL;
    return napi_create_string_utf8(env, text, length, &result) == napi_ok ? result : NULL;
}

napi_value ab_bytes(napi_env env, const uint8_t *data, size_t length) {
    napi_value buffer = NULL, typed = NULL;
    void *destination = NULL;
    if (napi_create_arraybuffer(env, length, &destination, &buffer) != napi_ok) return NULL;
    if (length) memcpy(destination, data, length);
    return napi_create_typedarray(env, napi_uint8_array, length, buffer, 0, &typed) == napi_ok ? typed : NULL;
}

napi_value ab_error(napi_env env, int status, const char *message) {
    napi_value text = ab_text(env, message, NAPI_AUTO_LENGTH), code = ab_int(env, status), error = NULL;
    if (!text || !code || napi_create_error(env, NULL, text, &error) != napi_ok ||
        napi_set_named_property(env, error, "status", code) != napi_ok) return NULL;
    return error;
}

napi_value ab_throw(napi_env env, int status, const char *message) {
    bool pending = false;
    if (napi_is_exception_pending(env, &pending) != napi_ok || pending) return NULL;
    napi_value error = ab_error(env, status, message);
    if (error) napi_throw(env, error);
    return NULL;
}

bool ab_get_args(napi_env env, napi_callback_info info, size_t want, napi_value *args) {
    size_t count = want;
    if (napi_get_cb_info(env, info, &count, args, NULL, NULL) == napi_ok && count == want) return true;
    ab_throw(env, ALLBLUE_ERR_INVALID_ARG, "Invalid native arguments");
    return false;
}

napi_value ab_property(napi_env env, napi_value object, const char *name) {
    napi_value value = NULL;
    napi_valuetype type;
    if (object && napi_get_named_property(env, object, name, &value) == napi_ok &&
        napi_typeof(env, value, &type) == napi_ok && type != napi_undefined) return value;
    return NULL;
}

bool ab_number(napi_env env, napi_value value, int64_t min, int64_t max, int64_t *out) {
    double number;
    if (!value || napi_get_value_double(env, value, &number) != napi_ok ||
        !isfinite(number) || number < (double)min || number > (double)max || trunc(number) != number) return false;
    *out = (int64_t)number;
    return true;
}

bool ab_view(napi_env env, napi_value value, const uint8_t **data, size_t *length) {
    napi_typedarray_type type;
    void *bytes = NULL;
    if (!value || napi_get_typedarray_info(env, value, &type, length, &bytes, NULL, NULL) != napi_ok ||
        type != napi_uint8_array || (*length && !bytes) || *length > ALLBLUE_NAPI_MAX_COPY) return false;
    *data = bytes;
    return true;
}

char *ab_copy_string(napi_env env, napi_value value, size_t max) {
    size_t length, copied;
    if (!value || napi_get_value_string_utf8(env, value, NULL, 0, &length) != napi_ok || length > max) return NULL;
    char *text = malloc(length + 1);
    if (text && napi_get_value_string_utf8(env, value, text, length + 1, &copied) == napi_ok &&
        copied == length && strlen(text) == length) return text;
    free(text);
    return NULL;
}

static napi_value supported_transports(napi_env env, napi_callback_info info) {
    (void)info;
    return ab_int(env, allblue_supported_transports());
}

static napi_value supports_transport(napi_env env, napi_callback_info info) {
    napi_value args[1];
    int64_t transport;
    if (!ab_get_args(env, info, 1, args)) return NULL;
    if (!ab_number(env, args[0], ALLBLUE_TRANSPORT_ALL, ALLBLUE_TRANSPORT_NET, &transport)) {
        return ab_throw(env, ALLBLUE_ERR_INVALID_ARG, "Unknown transport");
    }
    const uint32_t mask = allblue_supported_transports();
    return ab_bool(env, transport == ALLBLUE_TRANSPORT_ALL ? mask != 0 : (mask & (1u << transport)) != 0);
}

static napi_value init(napi_env env, napi_value exports) {
    if (allblue_abi_version() != ALLBLUE_ABI_VERSION) {
        return ab_throw(env, ALLBLUE_ERR_UNSUPPORTED, "Incompatible ALLBlue C ABI");
    }
    const napi_property_descriptor methods[] = {
        { "registerHost", NULL, allblue_napi_register_host, NULL, NULL, NULL, napi_default, NULL },
        { "invoke", NULL, allblue_napi_invoke, NULL, NULL, NULL, napi_default, NULL },
        { "subscribe", NULL, allblue_napi_subscribe, NULL, NULL, NULL, napi_default, NULL },
        { "unsubscribe", NULL, allblue_napi_unsubscribe, NULL, NULL, NULL, napi_default, NULL },
        { "channelSnapshot", NULL, ab_snapshot_method, NULL, NULL, NULL, napi_default, NULL },
        { "cancelWrites", NULL, ab_cancel_writes_method, NULL, NULL, NULL, napi_default, NULL },
        { "cancelOpen", NULL, ab_cancel_open_method, NULL, NULL, NULL, napi_default, NULL },
        { "supportedTransports", NULL, supported_transports, NULL, NULL, NULL, napi_default, NULL },
        { "supportsTransport", NULL, supports_transport, NULL, NULL, NULL, napi_default, NULL },
    };
    return napi_define_properties(env, exports, sizeof(methods) / sizeof(methods[0]), methods) == napi_ok
        ? exports : NULL;
}

#ifdef ALLBLUE_NAPI_HOST_TEST
NAPI_MODULE_INIT() { return init(env, exports); }
#else
static napi_module module = {
    .nm_version = 1,
    .nm_register_func = init,
    .nm_modname = "allblue_ohos_napi",
};

void allblue_ohos_napi_register_module(void) {
    napi_module_register(&module);
}
#endif
