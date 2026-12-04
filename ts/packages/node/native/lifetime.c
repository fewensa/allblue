#include "common.h"

// The external, active jobs and subscriptions can outlive each other. Only the
// loop modifies ownership. The cleanup hook also keeps this addon's code loaded
// while an abandoned channel is being freed during worker environment shutdown.
static void retired(Channel *c) {
    c->raw = NULL;
    release_parser(c->flow);
    c->flow = NULL;
    if (c->hook) {
        napi_remove_async_cleanup_hook(c->hook);
        c->hook = NULL;
    }
    if (c->finalized) free(c);
}
static void free_native(uv_work_t *work) {
    Channel *c = work->data;
    c->api.allblue_channel_free(c->raw);
}
static void free_complete(uv_work_t *work, int status) {
    Channel *c = work->data;
    if (status == UV_ECANCELED) free_native(work);
    c->freeing = false;
    retired(c);
}
static void advance(Channel *c) {
    if (c->users || c->freeing) return;
    if (!c->finalized && !c->shutting_down && !c->closed) return;
    if (c->raw && !c->closed) {
        c->freeing = true;
        c->cleanup_work.data = c;
        if (!uv_queue_work(c->loop, &c->cleanup_work, free_native, free_complete)) return;
        c->freeing = false;
    }
    // Explicit close has already drained the driver and its callbacks.
    if (c->raw) {
        record_disconnect_reason(c);
        c->api.allblue_channel_free(c->raw);
    }
    retired(c);
}
void release_channel_user(Channel *c) {
    --c->users;
    advance(c);
}
static void shutdown_channel(napi_async_cleanup_hook_handle hook, void *data) {
    (void)hook;
    Channel *c = data;
    c->shutting_down = true;
    advance(c);
}
bool track_channel(napi_env env, Channel *c) {
    c->users = 1; // The opening job owns the channel until it returns an external.
    if (napi_get_uv_event_loop(env, &c->loop) != napi_ok ||
        napi_add_async_cleanup_hook(env, shutdown_channel, c, &c->hook) != napi_ok) {
        fail(env, "Cannot register channel cleanup");
        return false;
    }
    return true;
}
void abandon_channel(Channel *c) {
    c->finalized = true;
    release_channel_user(c);
}
static void finalize_channel(napi_env env, void *data, void *hint) {
    (void)env; (void)hint;
    Channel *c = data;
    c->finalized = true;
    advance(c);
}
bool attach_channel(napi_env env, Channel *c, napi_value *result) {
    if (napi_create_external(env, c, finalize_channel, NULL, result) != napi_ok) return false;
    tag_channel(env, *result);
    release_channel_user(c);
    return true;
}
