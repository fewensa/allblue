#define _POSIX_C_SOURCE 200809L
#include "allblue/allblue.h"
#include <assert.h>
#include <pthread.h>
#include <time.h>

struct active_parser {
    allblue_channel_t *channel;
    allblue_custom_sink_t *sink;
    pthread_mutex_t lock;
    pthread_cond_t cv;
    int entered, removing, removed, release, calls;
};
static void blocking_parser(const uint8_t *p, size_t n, int32_t *delta, int32_t *mtu, void *ctx) {
    (void)p; (void)n; (void)delta; (void)mtu;
    struct active_parser *s = ctx;
    pthread_mutex_lock(&s->lock);
    s->calls++;
    s->entered = 1;
    pthread_cond_signal(&s->cv);
    while (!s->release) pthread_cond_wait(&s->cv, &s->lock);
    pthread_mutex_unlock(&s->lock);
}
static void *push(void *ctx) {
    struct active_parser *s = ctx;
    allblue_custom_sink_push_flow_control(s->sink, (const uint8_t *)"c", 1);
    return NULL;
}
static void *remove_parser(void *ctx) {
    struct active_parser *s = ctx;
    pthread_mutex_lock(&s->lock);
    s->removing = 1;
    pthread_cond_broadcast(&s->cv);
    pthread_mutex_unlock(&s->lock);
    assert(allblue_channel_set_custom_flow(s->channel, NULL) == ALLBLUE_OK);
    pthread_mutex_lock(&s->lock);
    s->removed = 1;
    pthread_mutex_unlock(&s->lock);
    return NULL;
}
void test_parser_drain(allblue_channel_t *channel, allblue_custom_sink_t *sink) {
    struct active_parser s = {.channel = channel, .sink = sink,
        .lock = PTHREAD_MUTEX_INITIALIZER, .cv = PTHREAD_COND_INITIALIZER};
    allblue_custom_flow_t flow = {.struct_size = sizeof(flow), .parse_fn = blocking_parser, .user_data = &s};
    assert(allblue_channel_set_custom_flow(channel, &flow) == ALLBLUE_OK);
    pthread_t writer, remover;
    assert(pthread_create(&writer, NULL, push, &s) == 0);
    pthread_mutex_lock(&s.lock);
    while (!s.entered) pthread_cond_wait(&s.cv, &s.lock);
    assert(pthread_create(&remover, NULL, remove_parser, &s) == 0);
    while (!s.removing) pthread_cond_wait(&s.cv, &s.lock);
    pthread_mutex_unlock(&s.lock);
    struct timespec delay = {0, 5000000L};
    nanosleep(&delay, NULL);
    pthread_mutex_lock(&s.lock);
    assert(!s.removed);
    s.release = 1;
    pthread_cond_broadcast(&s.cv);
    pthread_mutex_unlock(&s.lock);
    assert(pthread_join(writer, NULL) == 0);
    assert(pthread_join(remover, NULL) == 0);
    push(&s);
    assert(s.removed && s.calls == 1);
    pthread_cond_destroy(&s.cv);
    pthread_mutex_destroy(&s.lock);
}
