#include "bridge.h"
#include <stdatomic.h>

static void bind_stream(void *ctx, allblue_custom_sink_t *sink) { ((channel *)ctx)->sink = sink; }
static size_t packet_size(void *ctx) { return 64; }
static uint8_t ready(void *ctx) { return 1; }
static allblue_status_t echo(void *ctx, const uint8_t *p, size_t n, size_t *sent) {
    core.custom_sink_push_data(((channel *)ctx)->sink, p, n);
    *sent = n;
    return ALLBLUE_OK;
}

jlong CORE(loopback)(JNIEnv *env, jclass type) {
    channel *ch = allocate(env, sizeof(*ch));
    if (!ch) return 0;
    allblue_custom_driver_vtable_t driver = {
        .struct_size=sizeof(driver), .driver_ctx=ch, .on_bind_sink=bind_stream,
        .max_packet_size=packet_size, .is_write_ready=ready, .write_packet=echo};
    if (!check(env, core.open_custom(&driver, 0, ALLBLUE_WRITE_DEFAULT, &ch->handle), 0)) {
        if (ch->sink) core.custom_sink_free(ch->sink);
        free(ch);
        return 0;
    }
    return TOKEN(ch);
}

void CORE(pushFlow)(JNIEnv *env, jclass type, jlong token, jbyteArray packet) {
    channel *ch = HANDLE(channel, token);
    if (!ch->sink) {
        raise_java(env, "java/lang/IllegalStateException", "Expected a custom loopback");
        return;
    }
    char *data = copy_array(env, packet, 0);
    if (!data) return;
    core.custom_sink_push_flow_control(ch->sink, (const uint8_t *)data, (*env)->GetArrayLength(env, packet));
    free(data);
}

typedef struct {
    allblue_hid_input_sink_t *sink;
    atomic_bool locked;
    struct { uint8_t *data; size_t len; } feature[256];
} hid_loop;

static void bind_hid(void *ctx, allblue_hid_input_sink_t *sink) { ((hid_loop *)ctx)->sink = sink; }
static int32_t output(void *ctx, uint8_t id, const uint8_t *p, size_t n, size_t *sent) {
    int status = hid.input_sink_push(((hid_loop *)ctx)->sink, id, p, n);
    if (!status) *sent = n;
    return status;
}
static void lock_features(hid_loop *loop) {
    while (atomic_exchange_explicit(&loop->locked, 1, memory_order_acquire)) {}
}
static int32_t send_feature(void *ctx, uint8_t id, const uint8_t *data, size_t n) {
    hid_loop *loop = ctx;
    uint8_t *copy = malloc(n ? n : 1);
    if (!copy) return ALLBLUE_HID_ERR_INTERNAL;
    if (n) memcpy(copy, data, n);
    lock_features(loop);
    free(loop->feature[id].data);
    loop->feature[id].data = copy;
    loop->feature[id].len = n;
    atomic_store_explicit(&loop->locked, 0, memory_order_release);
    return 0;
}
static int32_t get_feature(void *ctx, uint8_t id, uint8_t *dest, size_t cap, size_t *size) {
    hid_loop *loop = ctx;
    lock_features(loop);
    size_t n = loop->feature[id].len;
    if (n <= cap && n) memcpy(dest, loop->feature[id].data, n);
    atomic_store_explicit(&loop->locked, 0, memory_order_release);
    if (n > cap) return ALLBLUE_HID_ERR_PACKET_TOO_BIG;
    *size = n;
    return 0;
}
static void destroy_hid(void *ctx) {
    hid_loop *loop = ctx;
    hid.input_sink_free(loop->sink);
    for (unsigned i = 0; i < 256; i++) free(loop->feature[i].data);
    free(loop);
}
jlong HID(loopback)(JNIEnv *env, jclass type) {
    hid_loop *loop = allocate(env, sizeof(*loop));
    if (!loop) return 0;
    atomic_init(&loop->locked, 0);
    allblue_hid_custom_vtable_t driver = {
        .struct_size=sizeof(driver), .user_data=loop, .bind=bind_hid, .write_output=output,
        .send_feature=send_feature, .get_feature=get_feature, .destroy=destroy_hid};
    allblue_hid_device_t *dev = NULL;
    check(env, hid.open_custom(&driver, &dev), 1);
    return TOKEN(dev);
}
