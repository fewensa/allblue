#include "common.h"

struct Parser {
    uv_mutex_t mutex;
    napi_threadsafe_function notify;
    napi_env env;
    bool shutdown;
};

// Node tears down TSFNs at environment exit even for a still-live driver.
// Stop new dispatches before that happens. Already queued requests receive
// a null environment in call_parser and still signal their waiting threads.
static void disable_parser(void *data) {
    Parser *p = data;
    uv_mutex_lock(&p->mutex);
    p->shutdown = true;
    p->notify = NULL;
    uv_mutex_unlock(&p->mutex);
}
void release_parser(Parser *p) {
    if (!p) return;
    // Called on the loop after the ABI has drained this parser.
    if (!p->shutdown) napi_remove_env_cleanup_hook(p->env, disable_parser, p);
    if (p->notify) napi_release_threadsafe_function(p->notify, napi_tsfn_release);
    uv_mutex_destroy(&p->mutex);
    free(p);
}

typedef struct {
    uv_sem_t done;
    const uint8_t *data;
    size_t length;
    int32_t credits, mtu;
} Request;

static void call_parser(napi_env env, napi_value fn, void *ctx, void *data) {
    (void)ctx;
    Request *r = data;
    if (env && fn) {
        napi_value receiver, result;
        napi_get_undefined(env, &receiver);
        napi_value packet = bytes(env, r->data, r->length);
        if (packet && napi_call_function(env, receiver, fn, 1, &packet, &result) == napi_ok) {
            napi_value delta = property(env, result, "creditDelta");
            napi_value mtu = property(env, result, "newMtu");
            if (delta) napi_get_value_int32(env, delta, &r->credits);
            if (mtu) napi_get_value_int32(env, mtu, &r->mtu);
        }
        // A parser failure grants no credit. Always wake the transport thread.
        bool pending;
        napi_is_exception_pending(env, &pending);
        if (pending) napi_get_and_clear_last_exception(env, &result);
    }
    uv_sem_post(&r->done);
}
static void parse(const uint8_t *data, size_t n, int32_t *credits, int32_t *mtu, void *ctx) {
    Request request = {.data = data, .length = n};
    if (uv_sem_init(&request.done, 0)) return;
    Parser *p = ctx;
    uv_mutex_lock(&p->mutex);
    napi_status status = p->notify ? napi_call_threadsafe_function(p->notify, &request, napi_tsfn_nonblocking) : napi_closing;
    if (status == napi_closing) p->notify = NULL;
    uv_mutex_unlock(&p->mutex);
    if (status == napi_ok) {
        uv_sem_wait(&request.done);
        *credits = request.credits;
        *mtu = request.mtu;
    }
    uv_sem_destroy(&request.done);
}
int parse_flow(napi_env env, Job *j, napi_value obj) {
    int64_t credits, mtu = 0;
    napi_value fn = property(env, obj, "parsePacket"), label;
    napi_value initial = property(env, obj, "initialMtu");
    if (!number(env, property(env, obj, "initialCredits"), 0, UINT32_MAX, &credits) ||
        (initial && !number(env, initial, 0, UINT32_MAX, &mtu))) return 0;
    napi_create_string_utf8(env, "ALLBlue flow", NAPI_AUTO_LENGTH, &label);
    Parser *p = calloc(1, sizeof(*p));
    if (!p || uv_mutex_init(&p->mutex)) { free(p); fail(env, "Cannot allocate parser"); return 0; }
    if (!fn || napi_create_threadsafe_function(env, fn, NULL, label, 0, 1, NULL, NULL,
            NULL, call_parser, &p->notify) != napi_ok) {
        uv_mutex_destroy(&p->mutex);
        free(p);
        fail(env, "Expected a synchronous flow parser");
        return 0;
    }
    p->env = env;
    napi_add_env_cleanup_hook(env, disable_parser, p);
    napi_unref_threadsafe_function(env, p->notify);
    j->parser = p;
    j->flow = (allblue_custom_flow_t){sizeof(j->flow), (uint32_t)credits, (uint32_t)mtu, parse, p};
    return 1;
}
