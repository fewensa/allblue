#include "sdk.h"
#include <pthread.h>
#include <string.h>
#include <time.h>

typedef struct {
    pthread_mutex_t lock;
    atomic_uint refs;
    napi_threadsafe_function notify;
    bool cleaned;
} Parser;

typedef struct {
    pthread_mutex_t lock;
    pthread_cond_t ready;
    atomic_uint refs;
    bool completed;
    int32_t credits, mtu;
    size_t length;
    uint8_t bytes[];
} Packet;

static void free_packet(Packet *packet) {
    if (atomic_fetch_sub_explicit(&packet->refs, 1, memory_order_acq_rel) != 1) return;
    pthread_cond_destroy(&packet->ready);
    pthread_mutex_destroy(&packet->lock);
    free(packet);
}

static void free_parser(Parser *parser) {
    if (atomic_fetch_sub_explicit(&parser->refs, 1, memory_order_acq_rel) != 1) return;
    pthread_mutex_destroy(&parser->lock);
    free(parser);
}

static void cleanup_parser(void *data) {
    Parser *parser = data;
    pthread_mutex_lock(&parser->lock);
    parser->cleaned = true;
    napi_threadsafe_function tsfn = parser->notify;
    parser->notify = NULL;
    pthread_mutex_unlock(&parser->lock);
    if (tsfn) napi_release_threadsafe_function(tsfn, napi_tsfn_abort);
}

static void finalize_parser(napi_env env, void *data, void *hint) {
    (void)hint;
    Parser *parser = data;
    if (env && !parser->cleaned) napi_remove_env_cleanup_hook(env, cleanup_parser, parser);
    free_parser(parser);
}

void ab_flow_release(void *data) {
    Parser *parser = data;
    if (!parser) return;
    pthread_mutex_lock(&parser->lock);
    napi_threadsafe_function tsfn = parser->notify;
    parser->notify = NULL;
    pthread_mutex_unlock(&parser->lock);
    if (tsfn) napi_release_threadsafe_function(tsfn, napi_tsfn_release);
    free_parser(parser);
}

static void call_parser(napi_env env, napi_value callback, void *context, void *data) {
    (void)context;
    Packet *packet = data;
    int32_t credits = 0, mtu = 0;
    if (env && callback) {
        napi_value bytes = ab_bytes(env, packet->bytes, packet->length), reply;
        if (bytes && napi_call_function(env, ab_undefined(env), callback, 1, &bytes, &reply) == napi_ok) {
            int64_t value;
            if (ab_number(env, ab_property(env, reply, "creditDelta"), INT32_MIN, INT32_MAX, &value)) credits = (int32_t)value;
            if (ab_number(env, ab_property(env, reply, "newMtu"), 0, INT32_MAX, &value)) mtu = (int32_t)value;
        }
        bool pending = false;
        if (napi_is_exception_pending(env, &pending) == napi_ok && pending) napi_get_and_clear_last_exception(env, &reply);
    }
    pthread_mutex_lock(&packet->lock);
    packet->credits = credits;
    packet->mtu = mtu;
    packet->completed = true;
    pthread_cond_signal(&packet->ready);
    pthread_mutex_unlock(&packet->lock);
    free_packet(packet);
}

static void parse(const uint8_t *bytes, size_t length, int32_t *credits, int32_t *mtu, void *data) {
    if (length > ALLBLUE_NAPI_MAX_COPY) return;
    Parser *parser = data;
    Packet *packet = calloc(1, sizeof(*packet) + length);
    if (!packet) return;
    if (pthread_mutex_init(&packet->lock, NULL) != 0) {
        free(packet);
        return;
    }
    if (pthread_cond_init(&packet->ready, NULL) != 0) {
        pthread_mutex_destroy(&packet->lock);
        free(packet);
        return;
    }
    packet->length = length;
    if (length) memcpy(packet->bytes, bytes, length);
    atomic_init(&packet->refs, 2);
    pthread_mutex_lock(&parser->lock);
    napi_status result = napi_closing;
    if (parser->notify) {
        result = napi_call_threadsafe_function(parser->notify, packet, napi_tsfn_nonblocking);
        if (result == napi_closing) parser->notify = NULL;
    }
    pthread_mutex_unlock(&parser->lock);
    if (result == napi_ok) {
        struct timespec until;
        timespec_get(&until, TIME_UTC);
        until.tv_sec += 2;
        pthread_mutex_lock(&packet->lock);
        while (!packet->completed) {
            if (pthread_cond_timedwait(&packet->ready, &packet->lock, &until) != 0) break;
        }
        if (packet->completed) {
            *credits = packet->credits;
            *mtu = packet->mtu;
        }
        pthread_mutex_unlock(&packet->lock);
    } else {
        free_packet(packet);
    }
    free_packet(packet);
}

bool ab_flow_create(napi_env env, napi_value value, allblue_custom_flow_t *flow, void **owner) {
    Fields fields = {true, env, value, NULL};
    uint32_t credits = (uint32_t)ab_get_number(&fields, "initialCredits", 0, UINT32_MAX, 0);
    uint32_t mtu = (uint32_t)ab_get_number(&fields, "initialMtu", 0, UINT32_MAX, 0);
    napi_value callback = ab_property(env, value, "parsePacket");
    if (!fields.ok || !callback) return false;
    Parser *parser = calloc(1, sizeof(*parser));
    if (!parser) return false;
    if (pthread_mutex_init(&parser->lock, NULL) != 0) {
        free(parser);
        return false;
    }
    atomic_init(&parser->refs, 2);
    napi_value label = ab_text(env, "ALLBlue flow parser", NAPI_AUTO_LENGTH);
    if (!label || napi_create_threadsafe_function(env, callback, NULL, label, 64, 1,
        parser, finalize_parser, NULL, call_parser, &parser->notify) != napi_ok) {
        pthread_mutex_destroy(&parser->lock);
        free(parser);
        return false;
    }
    if (napi_add_env_cleanup_hook(env, cleanup_parser, parser) != napi_ok) {
        parser->cleaned = true;
        ab_flow_release(parser);
        return false;
    }
    if (napi_unref_threadsafe_function(env, parser->notify) != napi_ok) {
        ab_flow_release(parser);
        return false;
    }
    *flow = (allblue_custom_flow_t){sizeof(*flow), credits, mtu, parse, parser};
    *owner = parser;
    return true;
}
