#include "common.h"

typedef struct {
    uint8_t *data;
    size_t len;
    bool present;
} FeatureSlot;

typedef struct {
    HidSymbols api;
    uv_mutex_t lock;
    allblue_hid_input_sink_t *sink;
    FeatureSlot features[256];
} LoopbackCtx;

static void loopback_bind(void *user_data, allblue_hid_input_sink_t *sink) {
    LoopbackCtx *ctx = user_data;
    uv_mutex_lock(&ctx->lock);
    ctx->sink = sink;
    uv_mutex_unlock(&ctx->lock);
}

static int32_t loopback_write_output(
    void *user_data,
    uint8_t report_id,
    const uint8_t *payload,
    size_t len,
    size_t *out_written
) {
    LoopbackCtx *ctx = user_data;
    uv_mutex_lock(&ctx->lock);
    allblue_hid_input_sink_t *sink = ctx->sink;
    int32_t status = ALLBLUE_HID_ERR_DISCONNECTED;
    if (sink) {
        status = ctx->api.allblue_hid_input_sink_push(sink, report_id, payload, len);
    }
    uv_mutex_unlock(&ctx->lock);
    if (status == ALLBLUE_HID_OK && out_written) {
        *out_written = len;
    }
    return status;
}

static int32_t loopback_send_feature(
    void *user_data,
    uint8_t report_id,
    const uint8_t *payload,
    size_t len
) {
    LoopbackCtx *ctx = user_data;
    uint8_t *copy = NULL;
    if (len > 0) {
        copy = malloc(len);
        if (!copy) return ALLBLUE_HID_ERR_INTERNAL;
        memcpy(copy, payload, len);
    }
    uv_mutex_lock(&ctx->lock);
    free(ctx->features[report_id].data);
    ctx->features[report_id].data = copy;
    ctx->features[report_id].len = len;
    ctx->features[report_id].present = true;
    uv_mutex_unlock(&ctx->lock);
    return ALLBLUE_HID_OK;
}

static int32_t loopback_get_feature(
    void *user_data,
    uint8_t report_id,
    uint8_t *buf,
    size_t cap,
    size_t *out_len
) {
    LoopbackCtx *ctx = user_data;
    uv_mutex_lock(&ctx->lock);
    FeatureSlot *slot = &ctx->features[report_id];
    if (!slot->present) {
        uv_mutex_unlock(&ctx->lock);
        return ALLBLUE_HID_ERR_NOT_FOUND;
    }
    if (slot->len > cap) {
        uv_mutex_unlock(&ctx->lock);
        return ALLBLUE_HID_ERR_PACKET_TOO_BIG;
    }
    if (slot->len > 0 && buf && slot->data) {
        memcpy(buf, slot->data, slot->len);
    }
    if (out_len) *out_len = slot->len;
    uv_mutex_unlock(&ctx->lock);
    return ALLBLUE_HID_OK;
}

static void loopback_destroy(void *user_data) {
    LoopbackCtx *ctx = user_data;
    allblue_hid_input_sink_t *sink = NULL;
    uv_mutex_lock(&ctx->lock);
    sink = ctx->sink;
    ctx->sink = NULL;
    for (size_t i = 0; i < 256; ++i) {
        free(ctx->features[i].data);
        ctx->features[i].data = NULL;
        ctx->features[i].len = 0;
        ctx->features[i].present = false;
    }
    uv_mutex_unlock(&ctx->lock);
    if (sink) ctx->api.allblue_hid_input_sink_free(sink);
    uv_mutex_destroy(&ctx->lock);
    free(ctx);
}

int32_t hid_open_loopback(const HidSymbols *api, allblue_hid_device_t **out_dev) {
    LoopbackCtx *ctx = calloc(1, sizeof(*ctx));
    if (!ctx) return ALLBLUE_HID_ERR_INTERNAL;
    ctx->api = *api;
    if (uv_mutex_init(&ctx->lock) != 0) {
        free(ctx);
        return ALLBLUE_HID_ERR_INTERNAL;
    }
    struct allblue_hid_custom_vtable_t vtable;
    memset(&vtable, 0, sizeof(vtable));
    vtable.struct_size = (uint32_t)sizeof(vtable);
    vtable.user_data = ctx;
    vtable.bind = loopback_bind;
    vtable.write_output = loopback_write_output;
    vtable.send_feature = loopback_send_feature;
    vtable.get_feature = loopback_get_feature;
    vtable.destroy = loopback_destroy;
    int32_t status = api->allblue_hid_open_custom(&vtable, out_dev);
    if (status != ALLBLUE_HID_OK) {
        loopback_destroy(ctx);
    }
    return status;
}
