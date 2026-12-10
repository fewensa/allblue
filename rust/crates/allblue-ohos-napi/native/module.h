#ifndef ALLBLUE_OHOS_NAPI_MODULE_H
#define ALLBLUE_OHOS_NAPI_MODULE_H

#ifdef ALLBLUE_NAPI_HOST_TEST
#include <node_api.h>
#else
#include <napi/native_api.h>
#endif

#include <allblue/allblue.h>
#include <allblue/allblue_hid.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>

#define ALLBLUE_NAPI_MAX_COPY (16 * 1024 * 1024)
#define ALLBLUE_NAPI_MAX_SAFE_NUMBER INT64_C(9007199254740991)

napi_value allblue_napi_register_host(napi_env env, napi_callback_info info);
napi_value allblue_napi_invoke(napi_env env, napi_callback_info info);
napi_value allblue_napi_subscribe(napi_env env, napi_callback_info info);
napi_value allblue_napi_unsubscribe(napi_env env, napi_callback_info info);

napi_value ab_error(napi_env env, int status, const char *message);
napi_value ab_throw(napi_env env, int status, const char *message);
napi_value ab_int(napi_env env, int64_t value);
napi_value ab_bool(napi_env env, bool value);
napi_value ab_undefined(napi_env env);
napi_value ab_bytes(napi_env env, const uint8_t *data, size_t length);
napi_value ab_text(napi_env env, const char *text, size_t length);
bool ab_get_args(napi_env env, napi_callback_info info, size_t want, napi_value *args);
napi_value ab_property(napi_env env, napi_value object, const char *name);
bool ab_number(napi_env env, napi_value value, int64_t min, int64_t max, int64_t *out);
bool ab_view(napi_env env, napi_value value, const uint8_t **data, size_t *length);
char *ab_copy_string(napi_env env, napi_value value, size_t max);

#endif
