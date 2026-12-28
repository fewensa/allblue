#include "common.h"

enum { HID_WATCH_REPORT = 0, HID_WATCH_DISCOVER = 1 };

typedef struct {
    int kind;
    uint8_t report_id;
    size_t length;
    struct allblue_hid_info_t *info;
    uint8_t data[];
} HidEvent;

typedef struct {
    napi_env env;
    napi_ref owner;
    HidDevice *device;
    HidSymbols api;
    allblue_hid_discoverer_t *discovery;
    uint64_t id;
    napi_threadsafe_function notify;
    napi_deferred *flushed;
    bool active;
    bool hooked;
} HidWatch;

static const napi_type_tag hid_watch_tag = {
    UINT64_C(0x52a19c7e6d4b30f2),
    UINT64_C(0x18e4f9b03c2a7d65)
};

static void deliver(napi_env env, napi_value fn, void *ctx, void *data) {
    (void)ctx;
    HidEvent *e = data;
    if (env && fn) {
        napi_value arg = NULL;
        napi_value receiver = NULL;
        if (e->kind == HID_WATCH_REPORT) {
            napi_value payload = hid_bytes(env, e->data, e->length);
            if (payload && napi_create_object(env, &arg) == napi_ok) {
                napi_set_named_property(env, arg, "reportId", hid_int(env, e->report_id));
                napi_set_named_property(env, arg, "data", payload);
            }
        } else if (e->info) {
            arg = hid_info_to_js(env, e->info);
        }
        napi_get_undefined(env, &receiver);
        if (arg) napi_call_function(env, receiver, fn, 1, &arg, NULL);
    }
    hid_drop_info(e->info);
    free(e);
}

static void post(HidWatch *w, HidEvent *e) {
    if (napi_call_threadsafe_function(w->notify, e, napi_tsfn_nonblocking) != napi_ok) {
        deliver(NULL, NULL, NULL, e);
    }
}

static void on_report(uint8_t report_id, const uint8_t *payload, size_t len, void *ctx) {
    if (len > SIZE_MAX - sizeof(HidEvent)) return;
    HidEvent *e = calloc(1, sizeof(HidEvent) + len);
    if (!e) return;
    e->kind = HID_WATCH_REPORT;
    e->report_id = report_id;
    e->length = len;
    if (len && payload) memcpy(e->data, payload, len);
    post(ctx, e);
}

static void on_device(const struct allblue_hid_info_t *info, void *ctx) {
    HidEvent *e = calloc(1, sizeof(HidEvent));
    if (!e) return;
    e->kind = HID_WATCH_DISCOVER;
    e->info = hid_copy_info(info);
    if (e->info) post(ctx, e);
    else free(e);
}

static void drain(HidWatch *w) {
    if (w->active) {
        if (w->discovery) w->api.allblue_hid_discover_stop(w->discovery);
        else if (w->device && w->device->raw) w->api.allblue_hid_unwatch(w->device->raw, w->id);
        w->active = false;
    }
    if (w->notify) {
        napi_release_threadsafe_function(w->notify, napi_tsfn_release);
        w->notify = NULL;
    }
    if (w->owner) {
        hid_release_device_user(w->device);
        napi_delete_reference(w->env, w->owner);
        w->owner = NULL;
    }
}

static void cleanup(void *data) {
    HidWatch *watch = data;
    watch->hooked = false;
    drain(watch);
}

static void flushed(napi_env env, void *data, void *hint) {
    (void)hint;
    napi_deferred *promise = data;
    if (env && *promise) {
        napi_value result = NULL;
        napi_get_undefined(env, &result);
        napi_resolve_deferred(env, *promise, result);
    }
    free(promise);
}

static void finalize(napi_env env, void *data, void *hint) {
    (void)hint;
    HidWatch *watch = data;
    if (watch->hooked) napi_remove_env_cleanup_hook(env, cleanup, data);
    drain(data);
    free(data);
}

napi_value hid_observe(napi_env env, napi_callback_info info) {
    napi_value args[4], label = NULL, token = NULL;
    void *ctx = NULL;
    int64_t kind = 0, capacity = 0;
    if (!hid_get_args(env, info, 4, args, &ctx) ||
        !hid_number(env, args[0], HID_WATCH_REPORT, HID_WATCH_DISCOVER, &kind) ||
        !hid_number(env, args[2], 0, UINT32_MAX, &capacity)) {
        return NULL;
    }
    HidBinding *b = ctx;
    if (!b->loaded) return hid_fail(env, "HID library not loaded");
    HidDevice *d = NULL;
    if (kind == HID_WATCH_REPORT) {
        d = hid_device_arg(env, args[1]);
        if (!d) return NULL;
        if (d->closing) {
            napi_throw(env, hid_js_error(env, ALLBLUE_HID_ERR_DISCONNECTED, "HID device closed"));
            return NULL;
        }
    }
    HidWatch *w = calloc(1, sizeof(*w));
    if (!w) return hid_fail(env, "Out of memory");
    w->api = b->api;
    w->device = d;
    w->env = env;
    napi_create_string_utf8(env, "ALLBlue HID subscription", NAPI_AUTO_LENGTH, &label);
    w->flushed = calloc(1, sizeof(*w->flushed));
    if (!w->flushed ||
        napi_create_threadsafe_function(env, args[3], NULL, label, (size_t)capacity, 1,
            w->flushed, flushed, NULL, deliver, &w->notify) != napi_ok) {
        free(w->flushed);
        free(w);
        return hid_fail(env, "Invalid HID subscription callback");
    }
    if (d) {
        if (napi_create_reference(env, args[1], 1, &w->owner) != napi_ok) {
            drain(w);
            free(w);
            return hid_fail(env, "Cannot retain HID device");
        }
        ++d->users;
    }
    int32_t status = ALLBLUE_HID_OK;
    if (kind == HID_WATCH_REPORT) {
        status = w->api.allblue_hid_watch_input_reports(d->raw, on_report, w, &w->id);
    } else {
        status = w->api.allblue_hid_discover(NULL, on_device, w, &w->discovery);
    }
    if (status != ALLBLUE_HID_OK) {
        napi_value err = hid_js_error(env, status, w->api.allblue_hid_last_error_message());
        drain(w);
        free(w);
        napi_throw(env, err);
        return NULL;
    }
    w->active = true;
    if (napi_create_external(env, w, finalize, NULL, &token) != napi_ok) {
        drain(w);
        free(w);
        return hid_fail(env, "Cannot retain HID subscription");
    }
    napi_type_tag_object(env, token, &hid_watch_tag);
    if (napi_add_env_cleanup_hook(env, cleanup, w) != napi_ok) {
        drain(w);
        return hid_fail(env, "Cannot register subscription cleanup");
    }
    w->hooked = true;
    return token;
}

static HidWatch *watch_argument(napi_env env, napi_callback_info info) {
    napi_value token = NULL;
    bool match = false;
    void *data = NULL;
    if (!hid_get_args(env, info, 1, &token, NULL)) return NULL;
    if (napi_check_object_type_tag(env, token, &hid_watch_tag, &match) != napi_ok || !match ||
        napi_get_value_external(env, token, &data) != napi_ok) {
        hid_fail(env, "Invalid HID subscription");
        return NULL;
    }
    return data;
}

napi_value hid_discovery_status(napi_env env, napi_callback_info info) {
    HidWatch *w = watch_argument(env, info);
    if (!w) return NULL;
    bool supported = w->active && w->discovery && w->api.allblue_hid_discover_status;
    if (supported) {
        int status = w->api.allblue_hid_discover_status(w->discovery);
        if (status) {
            napi_throw(env, hid_js_error(env, status, w->api.allblue_hid_last_error_message()));
            return NULL;
        }
    }
    napi_value value;
    napi_get_boolean(env, supported, &value);
    return value;
}

napi_value hid_stop_observing(napi_env env, napi_callback_info info) {
    HidWatch *w = watch_argument(env, info);
    if (!w) return NULL;
    napi_value result;
    if (w->notify) {
        if (napi_create_promise(env, w->flushed, &result) != napi_ok) {
            return hid_fail(env, "Cannot drain HID subscription");
        }
        drain(w);
    } else {
        napi_get_undefined(env, &result);
    }
    return result;
}
