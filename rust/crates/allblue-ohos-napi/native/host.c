#include "module.h"
#include <allblue/allblue_ohos.h>
#include <dlfcn.h>
#include <pthread.h>
#include <string.h>

typedef struct allblue_napi_call allblue_napi_call;
extern int32_t allblue_napi_start_host(napi_threadsafe_function);
extern bool allblue_napi_stop_host(napi_threadsafe_function);
extern int32_t allblue_napi_dispatch(void *, const allblue_ohos_request_t *, allblue_ohos_emit_fn, void *);
extern void allblue_napi_call_parts(const allblue_napi_call *, allblue_ohos_request_t *, uint32_t *);
extern void allblue_napi_drop_call(allblue_napi_call *);
extern bool allblue_napi_complete_host(uint32_t, int32_t, int64_t, const uint8_t *, const uint8_t *, size_t);

_Static_assert(sizeof(allblue_ohos_request_t) == 104, "Host request layout changed");
_Static_assert(offsetof(allblue_ohos_request_t, uuid) == 88, "Host UUID offset changed");

typedef int32_t (*register_host_fn)(const allblue_ohos_host_vtable_t *);
typedef struct {
    pthread_t owner;
    uint32_t capabilities;
} Host;

static Host host;

int32_t allblue_napi_enqueue_host(napi_threadsafe_function tsfn, allblue_napi_call *call) {
    const napi_status status = napi_call_threadsafe_function(tsfn, call, napi_tsfn_nonblocking);
    if (status == napi_ok) return ALLBLUE_OK;
    return status == napi_closing ? ALLBLUE_ERR_DISCONNECTED : ALLBLUE_ERR_BUSY;
}

static bool set(napi_env env, napi_value object, const char *key, napi_value value) {
    return value && napi_set_named_property(env, object, key, value) == napi_ok;
}

static napi_value request_value(napi_env env, const allblue_ohos_request_t *r) {
    napi_value object = NULL;
    if (napi_create_object(env, &object) != napi_ok ||
        !set(env, object, "operation", ab_int(env, r->operation)) ||
        !set(env, object, "timeoutMs", ab_int(env, r->timeout_ms)) ||
        !set(env, object, "handle", ab_int(env, (int64_t)r->handle)) ||
        !set(env, object, "flags", ab_int(env, r->flags)) ||
        !set(env, object, "arg0", ab_int(env, r->arg0)) ||
        !set(env, object, "arg1", ab_int(env, r->arg1)) ||
        !set(env, object, "arg2", ab_int(env, r->arg2)) ||
        !set(env, object, "arg3", ab_int(env, (int64_t)r->arg3)) ||
        !set(env, object, "readLimit", ab_int(env, (int64_t)r->read_limit)) ||
        !set(env, object, "text", ab_text(env, r->text, r->text_len)) ||
        !set(env, object, "data", ab_bytes(env, r->data, r->data_len)) ||
        !set(env, object, "uuid", ab_bytes(env, r->uuid, sizeof(r->uuid)))) return NULL;
    return object;
}

static napi_value complete(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value response = NULL;
    void *opaque = NULL;
    if (napi_get_cb_info(env, info, &argc, &response, NULL, &opaque) != napi_ok || !opaque) {
        return ab_bool(env, false);
    }
    uint32_t id = (uint32_t)(uintptr_t)opaque;
    int64_t status, value = 0;
    const uint8_t *data = NULL, *uuid = NULL;
    size_t length = 0, uuid_len = 0;
    napi_value field;
    if (argc != 1 || !ab_number(env, ab_property(env, response, "status"), ALLBLUE_ERR_CANCELLED, 0, &status)) {
        allblue_napi_complete_host(id, ALLBLUE_ERR_INTERNAL, 0, NULL, NULL, 0);
        return ab_bool(env, false);
    }
    if (!status) {
        field = ab_property(env, response, "value");
        if ((field && !ab_number(env, field, -ALLBLUE_NAPI_MAX_SAFE_NUMBER, ALLBLUE_NAPI_MAX_SAFE_NUMBER, &value)) ||
            ((field = ab_property(env, response, "data")) && !ab_view(env, field, &data, &length)) ||
            ((field = ab_property(env, response, "uuid")) && (!ab_view(env, field, &uuid, &uuid_len) || uuid_len != 16))) {
            allblue_napi_complete_host(id, ALLBLUE_ERR_INTERNAL, 0, NULL, NULL, 0);
            return ab_bool(env, false);
        }
    }
    return ab_bool(env, allblue_napi_complete_host(id, (int32_t)status, value, uuid, data, length));
}

static void call_js(napi_env env, napi_value dispatch, void *context, void *data) {
    (void)context;
    allblue_napi_call *call = data;
    if (!env || !dispatch) {
        // This is the TSFN abort path. Relay cleanup already woke waiters.
        allblue_napi_drop_call(call);
        return;
    }
    uint32_t id;
    allblue_ohos_request_t request;
    allblue_napi_call_parts(call, &request, &id);
    napi_value args[2] = { request_value(env, &request), NULL };
    allblue_napi_drop_call(call);
    if (args[0] &&
        napi_create_function(env, "completeHost", NAPI_AUTO_LENGTH, complete, (void *)(uintptr_t)id, &args[1]) == napi_ok &&
        napi_call_function(env, ab_undefined(env), dispatch, 2, args, NULL) == napi_ok) return;
    bool pending = false;
    if (napi_is_exception_pending(env, &pending) == napi_ok && pending) {
        napi_value ignored;
        napi_get_and_clear_last_exception(env, &ignored);
    }
    allblue_napi_complete_host(id, ALLBLUE_ERR_INTERNAL, 0, NULL, NULL, 0);
}

static void cleanup(void *data) {
    napi_threadsafe_function tsfn = data;
    if (allblue_napi_stop_host(tsfn)) napi_release_threadsafe_function(tsfn, napi_tsfn_abort);
}

static int32_t dispatch_host(void *context, const allblue_ohos_request_t *request,
    allblue_ohos_emit_fn emit, void *emit_context) {
    const Host *binding = context;
    if (request && request->struct_size >= sizeof(*request) && request->operation == ALLBLUE_OHOS_PROBE) {
        if (emit) emit(emit_context, binding->capabilities, NULL, NULL, 0);
        return ALLBLUE_OK;
    }
    // Never block the only thread that can service the ArkTS TSFN.
    if (pthread_equal(pthread_self(), binding->owner)) return ALLBLUE_ERR_BUSY;
    return allblue_napi_dispatch(context, request, emit, emit_context);
}

static register_host_fn load_register(const char *library) {
    void *handle = dlopen(library, RTLD_NOW | RTLD_LOCAL);
    if (!handle) return NULL;
    void *symbol = dlsym(handle, "allblue_ohos_register_host");
    register_host_fn result = NULL;
    _Static_assert(sizeof(result) == sizeof(symbol), "Unsupported function pointer size");
    memcpy(&result, &symbol, sizeof(result));
    // Both libraries are direct link dependencies of this addon.
    dlclose(handle);
    return result;
}

napi_value allblue_napi_register_host(napi_env env, napi_callback_info info) {
    napi_value args[2];
    napi_valuetype type;
    int64_t capabilities;
    if (!ab_get_args(env, info, 2, args)) return NULL;
    if (napi_typeof(env, args[0], &type) != napi_ok || type != napi_function ||
        !ab_number(env, args[1], 0, UINT32_MAX, &capabilities)) {
        return ab_throw(env, ALLBLUE_ERR_INVALID_ARG, "Expected a host callback and capability mask");
    }
    register_host_fn core = load_register("liballblue.so");
    register_host_fn hid = load_register("liballblue_hid.so");
    if (!core || !hid) return ab_throw(env, ALLBLUE_ERR_UNSUPPORTED, "Missing OHOS Host VTable in a native library");

    napi_threadsafe_function tsfn = NULL;
    napi_value label = ab_text(env, "ALLBlue OHOS host", NAPI_AUTO_LENGTH);
    if (!label || napi_create_threadsafe_function(env, args[0], NULL, label, 256, 1, NULL, NULL, NULL,
        call_js, &tsfn) != napi_ok) return ab_throw(env, ALLBLUE_ERR_INTERNAL, "Cannot create OHOS host callback");

    int32_t status = allblue_napi_start_host(tsfn);
    if (status) {
        napi_release_threadsafe_function(tsfn, napi_tsfn_abort);
        return ab_throw(env, status, "An OHOS host has already registered");
    }
    if (napi_add_env_cleanup_hook(env, cleanup, tsfn) != napi_ok) {
        cleanup(tsfn);
        return ab_throw(env, ALLBLUE_ERR_INTERNAL, "Cannot track the OHOS host runtime lifetime");
    }
    if (napi_unref_threadsafe_function(env, tsfn) != napi_ok) {
        napi_remove_env_cleanup_hook(env, cleanup, tsfn);
        cleanup(tsfn);
        return ab_throw(env, ALLBLUE_ERR_INTERNAL, "Cannot unref the OHOS host callback");
    }

    host.owner = pthread_self();
    host.capabilities = (uint32_t)capabilities;
    const allblue_ohos_host_vtable_t table = {
        .struct_size = sizeof(table),
        .abi_version = ALLBLUE_OHOS_HOST_ABI_VERSION,
        .context = &host,
        .dispatch = dispatch_host,
    };
    status = core(&table);
    if (status == ALLBLUE_OK) status = hid(&table);
    if (status != ALLBLUE_OK) {
        napi_remove_env_cleanup_hook(env, cleanup, tsfn);
        cleanup(tsfn);
        return ab_throw(env, status, "Cannot register the OHOS host with both native libraries");
    }
    return ab_undefined(env);
}
