#include "sdk.h"
#include <pthread.h>

typedef struct {
    pthread_mutex_t lock;
    atomic_uint refs;
    napi_threadsafe_function notify;
    napi_async_execute_callback execute;
    napi_async_complete_callback complete;
    void *job;
    bool cleaned;
    bool counted;
} BlockingWork;

static atomic_uint active_operations = 0;

static void release(BlockingWork *work) {
    if (atomic_fetch_sub_explicit(&work->refs, 1, memory_order_acq_rel) != 1) return;
    if (work->counted) atomic_fetch_sub_explicit(&active_operations, 1, memory_order_relaxed);
    pthread_mutex_destroy(&work->lock);
    free(work);
}

static void cleanup(void *data) {
    BlockingWork *work = data;
    pthread_mutex_lock(&work->lock);
    napi_threadsafe_function notify = work->notify;
    work->notify = NULL;
    work->cleaned = true;
    pthread_mutex_unlock(&work->lock);
    if (notify) napi_release_threadsafe_function(notify, napi_tsfn_abort);
}

static void finalize(napi_env env, void *data, void *hint) {
    (void)hint;
    BlockingWork *work = data;
    if (env && !work->cleaned) napi_remove_env_cleanup_hook(env, cleanup, work);
    release(work);
}

static void deliver(napi_env env, napi_value callback, void *context, void *data) {
    (void)callback;
    BlockingWork *work = context;
    work->complete(env, env ? napi_ok : napi_cancelled, data);
}

static void *run(void *data) {
    BlockingWork *work = data;
    work->execute(NULL, work->job);
    pthread_mutex_lock(&work->lock);
    napi_threadsafe_function notify = work->notify;
    work->notify = NULL;
    napi_status result = notify ? napi_call_threadsafe_function(notify, work->job, napi_tsfn_nonblocking) : napi_closing;
    pthread_mutex_unlock(&work->lock);
    if (result != napi_ok) work->complete(NULL, napi_cancelled, work->job);
    if (notify && result != napi_closing) napi_release_threadsafe_function(notify, napi_tsfn_release);
    release(work);
    return NULL;
}

int ab_start_blocking(napi_env env, napi_value label, void *job, napi_async_execute_callback execute,
    napi_async_complete_callback complete, bool close_job) {
    if (!close_job && atomic_fetch_add_explicit(&active_operations, 1, memory_order_relaxed) >= 128) {
        atomic_fetch_sub_explicit(&active_operations, 1, memory_order_relaxed);
        return ALLBLUE_ERR_BUSY;
    }
    BlockingWork *work = calloc(1, sizeof(*work));
    if (!work || pthread_mutex_init(&work->lock, NULL) != 0) {
        if (!close_job) atomic_fetch_sub_explicit(&active_operations, 1, memory_order_relaxed);
        free(work);
        return ALLBLUE_ERR_INTERNAL;
    }
    atomic_init(&work->refs, 1);
    work->counted = !close_job;
    work->execute = execute;
    work->complete = complete;
    work->job = job;
    if (napi_create_threadsafe_function(env, NULL, NULL, label, 1, 1, work, finalize,
        work, deliver, &work->notify) != napi_ok) {
        release(work);
        return ALLBLUE_ERR_INTERNAL;
    }
    atomic_fetch_add_explicit(&work->refs, 1, memory_order_relaxed);
    if (napi_add_env_cleanup_hook(env, cleanup, work) != napi_ok) {
        cleanup(work);
        release(work);
        return ALLBLUE_ERR_INTERNAL;
    }
    pthread_t thread;
    if (pthread_create(&thread, NULL, run, work) != 0) {
        napi_remove_env_cleanup_hook(env, cleanup, work);
        cleanup(work);
        release(work);
        return ALLBLUE_ERR_INTERNAL;
    }
    pthread_detach(thread);
    return ALLBLUE_OK;
}
