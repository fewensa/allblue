#ifndef ALLBLUE_EXAMPLE_LOOPBACK_DRIVER_H
#define ALLBLUE_EXAMPLE_LOOPBACK_DRIVER_H

#include <allblue/allblue.h>

/* A custom transport that echoes each packet back into the channel. The caller
 * owns the driver context until destroy returns. The driver owns the bound sink. */
struct loopback_driver {
    allblue_custom_sink_t *sink;
    size_t writes;
    size_t destroyed;
    size_t detached, closed;
    int fail_attach;
};

static inline void loopback_bind(void *ctx, allblue_custom_sink_t *sink) {
    ((struct loopback_driver *)ctx)->sink = sink;
}
static inline size_t loopback_mtu(void *ctx) { (void)ctx; return 64; }
static inline uint8_t loopback_ready(void *ctx) { (void)ctx; return 1; }
static inline allblue_status_t loopback_write(void *ctx, const uint8_t *p, size_t n, size_t *sent) {
    struct loopback_driver *d = (struct loopback_driver *)ctx;
    ++d->writes;
    allblue_custom_sink_push_data(d->sink, p, n);
    *sent = n;
    return ALLBLUE_OK;
}
static inline allblue_status_t loopback_close(void *ctx) { (void)ctx; return ALLBLUE_OK; }
static inline void loopback_destroy(void *ctx) {
    struct loopback_driver *d = (struct loopback_driver *)ctx;
    allblue_custom_sink_free(d->sink);
    ++d->destroyed;
}
static inline allblue_custom_driver_vtable_t loopback_table(struct loopback_driver *driver) {
    allblue_custom_driver_vtable_t table = {
        sizeof(allblue_custom_driver_vtable_t), driver, loopback_bind, loopback_mtu,
        loopback_ready, loopback_write, loopback_close, loopback_destroy
    };
    return table;
}
/* The external connection belongs to the caller unless explicitly transferred. */
static inline allblue_status_t external_attach(void *ctx, allblue_custom_sink_t *sink) {
    struct loopback_driver *d = (struct loopback_driver *)ctx;
    d->sink = sink;
    return d->fail_attach ? ALLBLUE_ERR_IO : ALLBLUE_OK;
}
static inline void external_detach(void *ctx, allblue_custom_sink_t *sink) {
    struct loopback_driver *d = (struct loopback_driver *)ctx;
    ++d->detached;
    /* This synchronous driver has no outstanding sink callbacks. */
    d->sink = NULL;
    allblue_custom_sink_free(sink);
}
static inline allblue_status_t external_close(void *ctx) {
    ++((struct loopback_driver *)ctx)->closed;
    return ALLBLUE_OK;
}
static inline void external_destroy(void *ctx) { ++((struct loopback_driver *)ctx)->destroyed; }
static inline allblue_status_t external_write(void *ctx, const uint8_t *p, size_t n,
        const allblue_custom_write_t *call, size_t *sent, uint8_t *uncertain) {
    *uncertain = 0;
    if (call->is_cancelled(call->context)) return ALLBLUE_ERR_CANCELLED;
    allblue_status_t status = loopback_write(ctx, p, n, sent);
    if (status == ALLBLUE_OK && call->submitted) call->submitted(call->context);
    return status;
}
static inline allblue_custom_driver_v2_t external_table(struct loopback_driver *d, int32_t framing) {
    allblue_custom_driver_v2_t table = {
        sizeof(allblue_custom_driver_v2_t), d, framing, ALLBLUE_WRITE_DRIVER_ACCEPTED, 1,
        external_attach, external_detach, loopback_mtu, loopback_ready, external_write,
        external_close, external_destroy, NULL
    };
    return table;
}
#endif
