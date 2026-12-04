#include "common.h"

static bool selector(napi_env env, Arena *arena, napi_value item, const char *name,
                     bool required, allblue_ble_uuid_match_t *out) {
    napi_value value = property(env, item, name);
    if (!value && !required) return true;
    if (value) {
        const char *kind = net_string(env, arena, property(env, value, "kind"));
        out->value = net_string(env, arena, property(env, value, "value"));
        if (kind && out->value) {
            if (!strcmp(kind, "exact")) out->kind = 0;
            else if (!strcmp(kind, "prefix")) out->kind = 1;
            else if (!strcmp(kind, "pattern")) out->kind = 2;
            else goto invalid;
            return true;
        }
    }
invalid:
    napi_throw(env, js_error(env, ALLBLUE_ERR_INVALID_ARG, "Invalid BLE UUID selector"));
    return false;
}
int parse_ble_candidates(napi_env env, Job *j, napi_value obj) {
    napi_value list = property(env, obj, "profileCandidates");
    if (!list) return 1;
    uint32_t count;
    if (napi_get_array_length(env, list, &count) != napi_ok) { fail(env, "Expected profileCandidates array"); return 0; }
    allblue_ble_profile_candidate_t *c = arena_alloc(&j->arena, count, sizeof(*c));
    if (count && !c) { fail(env, "Out of memory"); return 0; }
    for (uint32_t i = 0; i < count; ++i) {
        napi_value item;
        if (napi_get_element(env, list, i, &item) != napi_ok ||
            !selector(env, &j->arena, item, "service", true, &c[i].service) ||
            !selector(env, &j->arena, item, "write", true, &c[i].write) ||
            !selector(env, &j->arena, item, "notify", false, &c[i].notify) ||
            !selector(env, &j->arena, item, "flow", false, &c[i].flow)) return 0;
    }
    j->endpoint.ble.profile_candidates = c;
    j->endpoint.ble.profile_candidate_count = count;
    return 1;
}

void execute_ble(Job *j) {
    allblue_channel_t *ch = j->channel ? j->channel->raw : NULL;
    j->status = ALLBLUE_ERR_UNSUPPORTED;
    switch (j->op) {
    case BLE_ADAPTER:
        if (j->api.allblue_ble_adapter_state) j->status = j->api.allblue_ble_adapter_state(&j->mode);
        break;
    case BLE_READ:
        if (j->api.allblue_ble_read_characteristic) j->status = j->api.allblue_ble_read_characteristic(ch,
            j->service, j->characteristic, j->bytes, j->length, j->timeout, &j->count);
        break;
    case BLE_MTU:
        if (j->api.allblue_ble_mtu) j->status = j->api.allblue_ble_mtu(ch, &j->mtu);
        break;
    case BLE_PROFILE:
        if (j->api.allblue_ble_profile_info) j->status = j->api.allblue_ble_profile_info(ch, &j->profile_info);
        break;
    case BLE_WATCH_ADAPTER:
        if (j->api.allblue_ble_watch_adapter_state && j->api.allblue_ble_adapter_state_next &&
            j->api.allblue_ble_observer_free && j->api.allblue_ble_observer_cancel)
            j->status = j->api.allblue_ble_watch_adapter_state(&j->ble_observer);
        break;
    case BLE_WATCH_MTU:
        if (j->api.allblue_ble_watch_mtu && j->api.allblue_ble_mtu_next &&
            j->api.allblue_ble_observer_free && j->api.allblue_ble_observer_cancel)
            j->status = j->api.allblue_ble_watch_mtu(ch, &j->ble_observer);
        break;
    default: break;
    }
}
static napi_value limits(napi_env env, allblue_ble_mtu_t m) {
    napi_value obj;
    napi_create_object(env, &obj);
    if (m.att_mtu) napi_set_named_property(env, obj, "attMtu", integer(env, m.att_mtu));
    if (m.max_write_payload) napi_set_named_property(env, obj, "maxWritePayload", integer(env, m.max_write_payload));
    if (m.peer_limit) napi_set_named_property(env, obj, "peerLimit", integer(env, m.peer_limit));
    napi_set_named_property(env, obj, "effectivePayload", integer(env, m.effective_payload));
    return obj;
}
typedef struct {
    Api api;
    allblue_ble_observer_t *raw;
    bool mtu;
    uv_work_t cleanup;
} BleWatch;
static const napi_type_tag observer_tag = { UINT64_C(0xb82d31023d10e649), UINT64_C(0x9c18e979f29c4629) };

// Stop reading on the JS thread before releasing the native sampler off-thread.
static void free_observer(uv_work_t *req) {
    BleWatch *w = req->data;
    w->api.allblue_ble_observer_free(w->raw);
}
static void freed(uv_work_t *req, int status) { (void)status; free(req->data); }
static void release(napi_env env, void *data, void *hint) {
    (void)hint;
    BleWatch *w = data;
    w->api.allblue_ble_observer_cancel(w->raw);
    uv_loop_t *loop;
    w->cleanup.data = w;
    if (env && napi_get_uv_event_loop(env, &loop) == napi_ok &&
        !uv_queue_work(loop, &w->cleanup, free_observer, freed)) return;
    free_observer(&w->cleanup);
    free(w);
}
static napi_value wrap_observer(napi_env env, Job *j) {
    BleWatch *w = calloc(1, sizeof(*w));
    if (!w) return NULL;
    w->api = j->api;
    w->raw = j->ble_observer;
    w->mtu = j->op == BLE_WATCH_MTU;
    napi_value token;
    if (napi_create_object(env, &token) != napi_ok || napi_type_tag_object(env, token, &observer_tag) != napi_ok ||
        napi_wrap(env, token, w, release, NULL, NULL) != napi_ok) { free(w); return NULL; }
    j->ble_observer = NULL;
    return token;
}
napi_value ble_value(napi_env env, Job *j) {
    switch (j->op) {
    case BLE_ADAPTER: return integer(env, j->mode);
    case BLE_READ: return bytes(env, j->bytes, j->count);
    case BLE_MTU: return limits(env, j->mtu);
    case BLE_PROFILE: {
        allblue_ble_profile_info_t *p = &j->profile_info;
        napi_value obj, response;
        napi_create_object(env, &obj);
        set_text(env, obj, "serviceUuid", p->service_uuid);
        set_text(env, obj, "writeUuid", p->write_uuid);
        if (*p->notify_uuid) set_text(env, obj, "notifyUuid", p->notify_uuid);
        if (*p->flow_uuid) set_text(env, obj, "flowUuid", p->flow_uuid);
        napi_get_boolean(env, p->write_with_response != 0, &response);
        napi_set_named_property(env, obj, "writeWithResponse", response);
        napi_set_named_property(env, obj, "mode", integer(env, p->write_mode));
        return obj;
    }
    default: return wrap_observer(env, j);
    }
}
static BleWatch *watch_arg(napi_env env, napi_callback_info info, bool remove) {
    napi_value token;
    bool match = false;
    void *data = NULL;
    if (!get_args(env, info, 1, &token, NULL)) return NULL;
    if (napi_check_object_type_tag(env, token, &observer_tag, &match) != napi_ok || !match ||
        (remove ? napi_remove_wrap(env, token, &data) : napi_unwrap(env, token, &data)) != napi_ok) {
        fail(env, "Invalid BLE observer");
        return NULL;
    }
    return data;
}
napi_value ble_stop(napi_env env, napi_callback_info info) {
    BleWatch *w = watch_arg(env, info, true);
    if (!w) return NULL;
    release(env, w, NULL);
    napi_value v;
    napi_get_undefined(env, &v);
    return v;
}
napi_value ble_next(napi_env env, napi_callback_info info) {
    BleWatch *w = watch_arg(env, info, false);
    if (!w) return NULL;
    int32_t state;
    allblue_ble_mtu_t mtu;
    int status = w->mtu ? w->api.allblue_ble_mtu_next(w->raw, 0, &mtu) :
        w->api.allblue_ble_adapter_state_next(w->raw, 0, &state);
    if (!status) return w->mtu ? limits(env, mtu) : integer(env, state);
    napi_value v;
    if (status == ALLBLUE_ERR_TIMEOUT) napi_get_undefined(env, &v);
    else if (status == ALLBLUE_ERR_DISCONNECTED || status == ALLBLUE_ERR_CANCELLED) napi_get_null(env, &v);
    else { napi_throw(env, js_error(env, status, w->api.allblue_last_error_message())); return NULL; }
    return v;
}
