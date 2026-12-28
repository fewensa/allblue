#include "common.h"

enum { DATA, STATE, DISCOVER, PACKET, NET, CLASSIC, COMPLETE, NET_ERROR };
typedef struct {
    int kind;
    int32_t state;
    const char *diagnostic;
    size_t length;
    allblue_device_t *device;
    Advertisement *ad;
    Arena arena;
    allblue_net_detail_t *net;
    const char *service, *characteristic, *remote_ip, *source, *instance_name;
    uint16_t remote_port;
    uint8_t packet_kind;
    uint8_t data[];
} Event;
typedef struct {
    napi_env env;
    napi_ref owner;
    Channel *channel;
    Api api;
    allblue_discoverer_t *discovery;
    uint64_t id;
    napi_threadsafe_function notify;
    napi_deferred *flushed;
    bool active;
    bool hooked;
} Watch;
static const napi_type_tag watch_tag = { UINT64_C(0x298709fcb327be15), UINT64_C(0x9d4c7305d426ea95) };

static void deliver(napi_env env, napi_value fn, void *ctx, void *data) {
    (void)ctx;
    Event *e = data;
    if (env && fn) {
        napi_value arg, receiver;
        if (e->kind == DATA) arg = bytes(env, e->data, e->length);
        else if (e->kind == PACKET) {
            napi_create_object(env, &arg);
            napi_set_named_property(env, arg, "data", bytes(env, e->data, e->length));
            set_text(env, arg, "serviceUuid", e->service);
            set_text(env, arg, "characteristicUuid", e->characteristic);
            set_text(env, arg, "kind", e->packet_kind ? "flowControl" : "data");
            set_text(env, arg, "remoteIp", e->remote_ip);
            set_text(env, arg, "source", e->source);
            if (e->remote_ip) napi_set_named_property(env, arg, "remotePort", integer(env, e->remote_port));
        }
        else if (e->kind == STATE) arg = integer(env, e->state);
        else if (e->kind == NET) {
            arg = net_value(env, e->net);
            set_text(env, arg, "serviceInstanceName", e->instance_name);
        } else if (e->kind == NET_ERROR) arg = js_error(env, e->state, e->diagnostic);
        else if (e->kind == COMPLETE) napi_get_null(env, &arg);
        else {
            arg = device_value(env, e->device);
            set_advertisement(env, arg, e->ad);
        }
        napi_get_undefined(env, &receiver);
        if (arg) napi_call_function(env, receiver, fn, 1, &arg, NULL);
    }
    arena_free(&e->arena);
    drop_device(e->device);
    free(e);
}
static void post(Watch *w, Event *e) {
    if (napi_call_threadsafe_function(w->notify, e, napi_tsfn_nonblocking) != napi_ok)
        deliver(NULL, NULL, NULL, e);
}
static void on_data(const uint8_t *p, size_t n, void *ctx) {
    if (n > SIZE_MAX - sizeof(Event)) return;
    Event *e = calloc(1, sizeof(Event) + n);
    if (!e) return;
    if (n) memcpy(e->data, p, n);
    e->length = n;
    post(ctx, e);
}
static void on_packet(const allblue_packet_detail_t *p, void *ctx) {
    if (p->length > SIZE_MAX - sizeof(Event)) return;
    Event *e = calloc(1, sizeof(Event) + p->length);
    if (!e) return;
    e->kind = PACKET;
    e->length = p->length;
    if (p->length) memcpy(e->data, p->data, p->length);
    e->service = arena_text(&e->arena, p->service_uuid);
    e->characteristic = arena_text(&e->arena, p->characteristic_uuid);
    e->packet_kind = p->kind;
    e->remote_ip = arena_text(&e->arena, p->remote_ip);
    e->source = arena_text(&e->arena, p->source);
    e->remote_port = p->remote_port;
    if (!e->arena.failed) post(ctx, e);
    else deliver(NULL, NULL, NULL, e);
}

static void on_legacy_packet(const uint8_t *data, size_t length, const char *service, const char *characteristic, void *ctx) {
    allblue_packet_detail_t p = {.data=data, .length=length, .service_uuid=service, .characteristic_uuid=characteristic};
    on_packet(&p, ctx);
}
static void on_complete(void *ctx) {
    Event *e = calloc(1, sizeof(Event));
    if (e) { e->kind = COMPLETE; post(ctx, e); }
}
static void on_state(int32_t state, void *ctx) {
    Event *e = calloc(1, sizeof(Event));
    if (!e) return;
    e->kind = STATE;
    e->state = state;
    post(ctx, e);
}
static void on_device(const allblue_device_t *device, void *ctx) {
    Event *e = calloc(1, sizeof(Event));
    if (!e) return;
    e->kind = DISCOVER;
    e->device = copy_device(device);
    if (e->device) {
        Watch *w = ctx;
        e->ad = copy_advertisement(&e->arena, &w->api, device);
        post(w, e);
    }
    else free(e);
}
static void net_finished(int32_t status, const char *diagnostic, void *ctx) {
    if (!status) { on_complete(ctx); return; }
    Event *e = calloc(1, sizeof(*e));
    if (!e) return;
    e->kind = NET_ERROR;
    e->state = status;
    e->diagnostic = arena_text(&e->arena, diagnostic);
    post(ctx, e);
}
static void on_net(const allblue_net_detail_t *detail, void *ctx) {
    Event *e = calloc(1, sizeof(*e));
    if (!e) return;
    e->kind = NET;
    Watch *w = ctx;
    if (w->api.allblue_net_service_instance_name)
        e->instance_name = arena_text(&e->arena, w->api.allblue_net_service_instance_name(detail));
    e->net = copy_net(&e->arena, detail);
    if (e->net) post(ctx, e);
    else deliver(NULL, NULL, NULL, e);
}
static void drain(Watch *w) {
    if (w->active) {
        if (w->discovery) w->api.allblue_discover_stop(w->discovery);
        else w->api.allblue_channel_unwatch(w->channel->raw, w->id);
        w->active = false;
    }
    // No transport callback can access the TSFN after native drain returns.
    if (w->notify) napi_release_threadsafe_function(w->notify, napi_tsfn_release);
    w->notify = NULL;
    if (w->owner) {
        release_channel_user(w->channel);
        napi_delete_reference(w->env, w->owner);
        w->owner = NULL;
    }
}
static void cleanup(void *data) {
    Watch *watch = data;
    watch->hooked = false;
    drain(watch);
}
static void flushed(napi_env env, void *data, void *hint) {
    (void)hint;
    napi_deferred *promise = data;
    if (env && *promise) {
        napi_value result;
        napi_get_undefined(env, &result);
        napi_resolve_deferred(env, *promise, result);
    }
    free(promise);
}
static void finalize(napi_env env, void *data, void *hint) {
    (void)hint;
    Watch *watch = data;
    if (watch->hooked) napi_remove_env_cleanup_hook(env, cleanup, data);
    drain(data);
    free(data);
}
napi_value observe(napi_env env, napi_callback_info info) {
    napi_value args[4], label, token;
    void *ctx;
    int64_t kind, option = 0;
    if (!get_args(env, info, 4, args, &ctx) || !number(env, args[0], DATA, CLASSIC, &kind) ||
        (kind != NET && !number(env, args[2], 0, UINT32_MAX, &option))) return NULL;
    Binding *b = ctx;
    if (!b->loaded) return fail(env, "Library not loaded");
    if (kind == NET && !b->api.allblue_discover_net) {
        napi_throw(env, js_error(env, ALLBLUE_ERR_UNSUPPORTED, "Native library lacks network discovery"));
        return NULL;
    }
    if (kind == CLASSIC && !b->api.allblue_discover_classic) return fail(env, "Native library lacks Classic discovery options");
    if (kind == PACKET && !b->api.allblue_channel_watch_packet_details && !b->api.allblue_channel_watch_packets) return fail(env,"Native library does not support packet watchers");
    Channel *c = NULL;
    if (kind != DISCOVER && kind != NET && kind != CLASSIC) {
        c = channel_arg(env, args[1]);
        if (!c) return NULL;
        if (c->closing) { napi_throw(env, js_error(env, -5, "Channel closed")); return NULL; }
    }
    Watch *w = calloc(1, sizeof(*w));
    if (!w) return fail(env, "Out of memory");
    w->api = b->api;
    w->channel = c;
    w->env = env;
    napi_create_string_utf8(env, "ALLBlue subscription", NAPI_AUTO_LENGTH, &label);
    w->flushed = calloc(1, sizeof(*w->flushed));
    if (!w->flushed || napi_create_threadsafe_function(env, args[3], NULL, label, (kind == DATA || kind == PACKET) ? (size_t)option : 0,
            1, w->flushed, flushed, NULL, deliver, &w->notify) != napi_ok) {
        free(w->flushed);
        free(w);
        return fail(env, "Invalid subscription callback");
    }
    int status;
    if (c) {
        if (napi_create_reference(env, args[1], 1, &w->owner) != napi_ok) {
            drain(w); free(w); return fail(env, "Cannot retain channel");
        }
        ++c->users;
    }
    if (kind == DATA) status = w->api.allblue_channel_watch(c->raw, on_data, w, &w->id);
    else if (kind == CLASSIC) status = w->api.allblue_discover_classic((uint8_t)option, on_complete, NULL, on_device, w, &w->discovery);
    else if (kind == PACKET && w->api.allblue_channel_watch_packet_details) status = w->api.allblue_channel_watch_packet_details(c->raw, on_packet, w, &w->id);
    else if (kind == PACKET) status = w->api.allblue_channel_watch_packets(c->raw, on_legacy_packet, w, &w->id);
    else if (kind == STATE) status = w->api.allblue_channel_watch_state(c->raw, on_state, w, &w->id);
    else if (kind == NET) status = start_net(env, &w->api, args[2], on_net, net_finished, w, &w->discovery);
    else status = w->api.allblue_discover((int32_t)option, NULL, on_device, w, &w->discovery);
    if (status) {
        napi_value error = js_error(env, status, w->api.allblue_last_error_message());
        drain(w); free(w); napi_throw(env, error); return NULL;
    }
    w->active = true;
    if (napi_create_external(env, w, finalize, NULL, &token) != napi_ok) {
        drain(w); free(w); return fail(env, "Cannot retain subscription");
    }
    napi_type_tag_object(env, token, &watch_tag);
    if (napi_add_env_cleanup_hook(env, cleanup, w) != napi_ok) {
        drain(w);
        return fail(env, "Cannot register subscription cleanup");
    }
    w->hooked = true;
    return token;
}
static Watch *watch_arg(napi_env env, napi_callback_info info) {
    napi_value token;
    bool match = false;
    void *data;
    if (!get_args(env, info, 1, &token, NULL)) return NULL;
    if (napi_check_object_type_tag(env, token, &watch_tag, &match) != napi_ok || !match ||
        napi_get_value_external(env, token, &data) != napi_ok) {
        fail(env, "Invalid subscription");
        return NULL;
    }
    return data;
}

napi_value accept_udp(napi_env env, napi_callback_info info) {
    Watch *w = watch_arg(env, info);
    if (!w) return NULL;
    if (!w->active || !w->discovery || !w->api.allblue_net_accept_udp)
        return fail(env, "No live deferred network discovery");
    int status = w->api.allblue_net_accept_udp(w->discovery);
    if (status) { napi_throw(env, js_error(env, status, w->api.allblue_last_error_message())); return NULL; }
    napi_value result;
    napi_get_undefined(env, &result);
    return result;
}

napi_value stop_observing(napi_env env, napi_callback_info info) {
    Watch *w = watch_arg(env, info);
    if (!w) return NULL;
    napi_value result;
    if (w->notify) {
        if (napi_create_promise(env, w->flushed, &result) != napi_ok) return fail(env, "Cannot drain subscription");
        drain(w);
    } else napi_get_undefined(env, &result);
    return result;
}
