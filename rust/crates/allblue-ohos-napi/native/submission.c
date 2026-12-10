#include "sdk.h"
#include <pthread.h>

struct Submission {
    pthread_mutex_t lock;
    atomic_uint refs;
    atomic_bool submitted;
    napi_threadsafe_function notify;
    napi_ref callback;
    bool cleaned;
    bool delivered;
};

static void release(Submission *state) {
    if (atomic_fetch_sub_explicit(&state->refs, 1, memory_order_acq_rel) != 1) return;
    pthread_mutex_destroy(&state->lock);
    free(state);
}

static void cleanup(void *data) {
    Submission *state = data;
    pthread_mutex_lock(&state->lock);
    napi_threadsafe_function notify = state->notify;
    state->notify = NULL;
    state->cleaned = true;
    pthread_mutex_unlock(&state->lock);
    if (notify) napi_release_threadsafe_function(notify, napi_tsfn_abort);
}

static void finalize(napi_env env, void *data, void *hint) {
    (void)hint;
    Submission *state = data;
    if (env) {
        if (!state->cleaned) napi_remove_env_cleanup_hook(env, cleanup, state);
        if (state->callback) napi_delete_reference(env, state->callback);
    }
    state->callback = NULL;
    release(state);
}

static void deliver(napi_env env, napi_value callback, void *context, void *data) {
    (void)data;
    Submission *state = context;
    if (!env || !callback || state->delivered) return;
    state->delivered = true;
    if (napi_call_function(env, ab_undefined(env), callback, 0, NULL, NULL) == napi_pending_exception) {
        napi_value ignored;
        napi_get_and_clear_last_exception(env, &ignored);
    }
}

Submission *ab_submission_create(napi_env env, napi_value callback) {
    napi_valuetype type;
    if (napi_typeof(env, callback, &type) != napi_ok || type != napi_function) return NULL;
    Submission *state = calloc(1, sizeof(*state));
    if (!state) return NULL;
    if (pthread_mutex_init(&state->lock, NULL) != 0) {
        free(state);
        return NULL;
    }
    atomic_init(&state->refs, 2);
    atomic_init(&state->submitted, false);
    napi_value label = ab_text(env, "ALLBlue write submission", NAPI_AUTO_LENGTH);
    if (!label || napi_create_reference(env, callback, 1, &state->callback) != napi_ok ||
        napi_create_threadsafe_function(env, callback, NULL, label, 1, 1, state, finalize,
            state, deliver, &state->notify) != napi_ok) {
        if (state->callback) napi_delete_reference(env, state->callback);
        pthread_mutex_destroy(&state->lock);
        free(state);
        return NULL;
    }
    if (napi_add_env_cleanup_hook(env, cleanup, state) != napi_ok) {
        state->cleaned = true;
        ab_submission_release(state);
        return NULL;
    }
    return state;
}

void ab_submission_notify(void *data) {
    Submission *state = data;
    if (atomic_exchange_explicit(&state->submitted, true, memory_order_acq_rel)) return;
    pthread_mutex_lock(&state->lock);
    if (state->notify &&
        napi_call_threadsafe_function(state->notify, NULL, napi_tsfn_nonblocking) == napi_closing) {
        state->notify = NULL;
    }
    pthread_mutex_unlock(&state->lock);
}

void ab_submission_settle(napi_env env, Submission *state) {
    // Async work can reach its completion callback before the TSFN callback.
    // Deliver on the ArkTS thread here too, with the same once-only guard.
    if (!state || !state->callback || state->cleaned || !atomic_load_explicit(&state->submitted, memory_order_acquire)) return;
    napi_value callback = NULL;
    if (napi_get_reference_value(env, state->callback, &callback) == napi_ok) deliver(env, callback, state, NULL);
}

void ab_submission_release(Submission *state) {
    if (!state) return;
    pthread_mutex_lock(&state->lock);
    napi_threadsafe_function notify = state->notify;
    state->notify = NULL;
    pthread_mutex_unlock(&state->lock);
    if (notify) napi_release_threadsafe_function(notify, napi_tsfn_release);
    release(state);
}
