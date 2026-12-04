#include "common.h"
#include <math.h>

static const napi_type_tag hid_device_tag = {
    UINT64_C(0x7c8e5194b831a027),
    UINT64_C(0x4b1d9f06e3a258c1)
};

napi_value hid_fail(napi_env env, const char *text) {
    napi_throw_error(env, NULL, text);
    return NULL;
}

int hid_get_args(napi_env env, napi_callback_info info, size_t want, napi_value *args, void **ctx) {
    size_t count = want;
    if (napi_get_cb_info(env, info, &count, args, NULL, ctx) != napi_ok || count != want) {
        hid_fail(env, "Invalid native arguments");
        return 0;
    }
    return 1;
}

napi_value hid_int(napi_env env, int64_t value) {
    napi_value n = NULL;
    napi_create_int64(env, value, &n);
    return n;
}

int hid_number(napi_env env, napi_value value, int64_t min, int64_t max, int64_t *out) {
    double n;
    if (!value || napi_get_value_double(env, value, &n) != napi_ok ||
        !isfinite(n) || n < (double)min || n > (double)max || n != (double)(int64_t)n) {
        hid_fail(env, "Integer outside native range");
        return 0;
    }
    *out = (int64_t)n;
    return 1;
}

napi_value hid_bytes(napi_env env, const uint8_t *data, size_t size) {
    napi_value buffer = NULL;
    napi_value view = NULL;
    void *ptr = NULL;
    if (napi_create_arraybuffer(env, size, &ptr, &buffer) != napi_ok) return NULL;
    if (size && data) memcpy(ptr, data, size);
    if (napi_create_typedarray(env, napi_uint8_array, size, buffer, 0, &view) != napi_ok) return NULL;
    return view;
}

napi_value hid_js_error(napi_env env, int32_t code, const char *message) {
    napi_value text = NULL;
    napi_value error = NULL;
    napi_create_string_utf8(env, message ? message : "HID operation failed", NAPI_AUTO_LENGTH, &text);
    napi_create_error(env, NULL, text, &error);
    napi_set_named_property(env, error, "status", hid_int(env, code));
    return error;
}

char *hid_string_copy(napi_env env, napi_value value) {
    size_t n = 0;
    if (napi_get_value_string_utf8(env, value, NULL, 0, &n) != napi_ok) return NULL;
    char *s = malloc(n + 1);
    if (s && napi_get_value_string_utf8(env, value, s, n + 1, &n) == napi_ok && strlen(s) == n) {
        return s;
    }
    free(s);
    return NULL;
}

static char *dup_cstr(const char *s) {
    if (!s) return NULL;
    size_t len = strlen(s);
    char *copy = malloc(len + 1);
    if (copy) memcpy(copy, s, len + 1);
    return copy;
}

struct allblue_hid_info_t *hid_copy_info(const struct allblue_hid_info_t *src) {
    if (!src) return NULL;
    struct allblue_hid_info_t *copy = calloc(1, sizeof(*copy));
    if (!copy) return NULL;
    *copy = *src;
    copy->id = dup_cstr(src->id);
    copy->path = dup_cstr(src->path);
    copy->serial_number = dup_cstr(src->serial_number);
    copy->manufacturer = dup_cstr(src->manufacturer);
    copy->product = dup_cstr(src->product);
    return copy;
}

void hid_drop_info(struct allblue_hid_info_t *info) {
    if (!info) return;
    free((void *)info->id);
    free((void *)info->path);
    free((void *)info->serial_number);
    free((void *)info->manufacturer);
    free((void *)info->product);
    free(info);
}

static void set_str(napi_env env, napi_value obj, const char *key, const char *value) {
    napi_value v = NULL;
    if (value) napi_create_string_utf8(env, value, NAPI_AUTO_LENGTH, &v);
    else napi_get_null(env, &v);
    napi_set_named_property(env, obj, key, v);
}

napi_value hid_info_to_js(napi_env env, const struct allblue_hid_info_t *info) {
    napi_value obj = NULL;
    napi_create_object(env, &obj);
    set_str(env, obj, "id", info->id ? info->id : "");
    set_str(env, obj, "path", info->path ? info->path : "");
    napi_set_named_property(env, obj, "vid", hid_int(env, info->vid));
    napi_set_named_property(env, obj, "pid", hid_int(env, info->pid));
    napi_set_named_property(env, obj, "releaseNumber", hid_int(env, info->release_number));
    napi_set_named_property(env, obj, "usagePage", hid_int(env, info->usage_page));
    napi_set_named_property(env, obj, "usage", hid_int(env, info->usage));
    napi_set_named_property(env, obj, "busType", hid_int(env, info->bus_type));
    set_str(env, obj, "serialNumber", info->serial_number);
    set_str(env, obj, "manufacturer", info->manufacturer);
    set_str(env, obj, "product", info->product);
    napi_set_named_property(env, obj, "maxInputReportLen", hid_int(env, (int64_t)info->max_input_report_len));
    napi_set_named_property(env, obj, "maxOutputReportLen", hid_int(env, (int64_t)info->max_output_report_len));
    napi_set_named_property(env, obj, "maxFeatureReportLen", hid_int(env, (int64_t)info->max_feature_report_len));
    return obj;
}

static void retired(HidDevice *d) {
    d->raw = NULL;
    if (d->hook) {
        napi_remove_async_cleanup_hook(d->hook);
        d->hook = NULL;
    }
    if (d->finalized) free(d);
}

static void free_native(uv_work_t *work) {
    HidDevice *d = work->data;
    d->api.allblue_hid_free(d->raw);
}

static void free_complete(uv_work_t *work, int status) {
    HidDevice *d = work->data;
    if (status == UV_ECANCELED) free_native(work);
    d->freeing = false;
    retired(d);
}

static void advance(HidDevice *d) {
    if (d->users || d->freeing) return;
    if (!d->finalized && !d->shutting_down && !d->closed) return;
    if (d->raw && !d->closed) {
        d->freeing = true;
        d->cleanup_work.data = d;
        if (!uv_queue_work(d->loop, &d->cleanup_work, free_native, free_complete)) return;
        d->freeing = false;
    }
    if (d->raw) d->api.allblue_hid_free(d->raw);
    retired(d);
}

void hid_release_device_user(HidDevice *d) {
    --d->users;
    advance(d);
}

static void shutdown_device(napi_async_cleanup_hook_handle hook, void *data) {
    (void)hook;
    HidDevice *d = data;
    d->shutting_down = true;
    advance(d);
}

bool hid_track_device(napi_env env, HidDevice *d) {
    d->users = 1;
    if (napi_get_uv_event_loop(env, &d->loop) != napi_ok ||
        napi_add_async_cleanup_hook(env, shutdown_device, d, &d->hook) != napi_ok) {
        hid_fail(env, "Cannot register HID cleanup");
        return false;
    }
    return true;
}

void hid_abandon_device(HidDevice *d) {
    d->finalized = true;
    hid_release_device_user(d);
}

static void finalize_device(napi_env env, void *data, void *hint) {
    (void)env;
    (void)hint;
    HidDevice *d = data;
    d->finalized = true;
    advance(d);
}

bool hid_attach_device(napi_env env, HidDevice *d, napi_value *result) {
    if (napi_create_external(env, d, finalize_device, NULL, result) != napi_ok) return false;
    napi_type_tag_object(env, *result, &hid_device_tag);
    hid_release_device_user(d);
    return true;
}

HidDevice *hid_device_arg(napi_env env, napi_value value) {
    bool match = false;
    void *ptr = NULL;
    if (napi_check_object_type_tag(env, value, &hid_device_tag, &match) != napi_ok || !match ||
        napi_get_value_external(env, value, &ptr) != napi_ok || !ptr) {
        hid_fail(env, "Expected a HID device handle");
        return NULL;
    }
    return ptr;
}

static bool optional_symbol(const char *name) {
    if (strcmp(name, "allblue_hid_prepare_output_write") == 0 ||
        strcmp(name, "allblue_hid_prepared_output_write_report") == 0 ||
        strcmp(name, "allblue_hid_prepared_write_free") == 0 ||
        strcmp(name, "allblue_hid_cancel_writes") == 0) return true;
    return strncmp(name, "allblue_hid_open_control_", sizeof("allblue_hid_open_control_") - 1) == 0 ||
        strcmp(name, "allblue_hid_open_with_control") == 0 ||
        strcmp(name, "allblue_hid_open_android_fd_with_control") == 0 ||
        strcmp(name, "allblue_hid_is_discovering") == 0 ||
        strcmp(name, "allblue_hid_discover_status") == 0 ||
        strcmp(name, "allblue_hid_watch_discovery_state") == 0 ||
        strncmp(name, "allblue_hid_discovery_state_", sizeof("allblue_hid_discovery_state_") - 1) == 0;
}

static napi_value load(napi_env env, napi_callback_info info) {
    napi_value path = NULL;
    napi_value result = NULL;
    void *ctx = NULL;
    if (!hid_get_args(env, info, 1, &path, &ctx)) return NULL;
    HidBinding *b = ctx;
    if (!b->loaded) {
        char *name = hid_string_copy(env, path);
        if (!name) return hid_fail(env, "Expected a library path");
        int status = uv_dlopen(name, &b->library);
        free(name);
        if (status) {
            hid_fail(env, uv_dlerror(&b->library));
            uv_dlclose(&b->library);
            return NULL;
        }
#define LOAD(symbol) do { \
    void *address = NULL; \
    if (uv_dlsym(&b->library, #symbol, &address)) { \
        if (optional_symbol(#symbol)) break; \
        uv_dlclose(&b->library); \
        return hid_fail(env, "Missing " #symbol); \
    } \
    _Static_assert(sizeof(address) == sizeof(b->api.symbol), "Unsupported pointer size"); \
    memcpy(&b->api.symbol, &address, sizeof(address)); \
} while (0);
#include "symbols.inc"
#undef LOAD
        b->loaded = 1;
    }
    napi_get_undefined(env, &result);
    return result;
}

static void free_binding(napi_env env, void *data, void *hint) {
    (void)env;
    (void)hint;
    free(data);
}

NAPI_MODULE_INIT() {
    HidBinding *b = calloc(1, sizeof(*b));
    if (!b) return hid_fail(env, "Out of memory");
    napi_add_finalizer(env, exports, b, free_binding, NULL, NULL);
#define METHOD(name, cb) {name, NULL, cb, NULL, NULL, NULL, napi_default, b}
    napi_property_descriptor methods[] = {
        METHOD("load", load),
        METHOD("run", hid_run_job),
        METHOD("cancelWrites", hid_cancel_writes),
        METHOD("openToken", hid_open_token), METHOD("cancelOpen", hid_cancel_open),
        METHOD("discoveryCurrent", hid_discovery_current), METHOD("discoveryStart", hid_discovery_start),
        METHOD("discoveryNext", hid_discovery_next), METHOD("discoveryClose", hid_discovery_close),
        METHOD("observe", hid_observe),
        METHOD("stop", hid_stop_observing), METHOD("discoveryStatus", hid_discovery_status),
        METHOD("lock", hid_lock_file),
    };
#undef METHOD
    napi_define_properties(env, exports, sizeof(methods) / sizeof(*methods), methods);
    return exports;
}
