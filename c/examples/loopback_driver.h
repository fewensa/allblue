#ifndef ALLBLUE_EXAMPLE_LOOPBACK_DRIVER_H
#define ALLBLUE_EXAMPLE_LOOPBACK_DRIVER_H

#include <allblue/allblue.h>

/* A custom transport that echoes each packet back into the channel. The caller
 * owns the driver context until destroy returns. The driver owns the bound sink. */
struct loopback_driver {
    allblue_custom_sink_t *sink;
    size_t writes;
    size_t destroyed;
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
#endif
