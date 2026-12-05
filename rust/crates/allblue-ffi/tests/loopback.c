#define _POSIX_C_SOURCE 200809L
#include "allblue/allblue.h"

#include <assert.h>
#include <stdatomic.h>
#include <pthread.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define OK(expr) assert((expr) == ALLBLUE_OK)
_Static_assert(ALLBLUE_WRITE_CUSTOM_FLOW == 1000, "custom wire value");

void test_parser_drain(allblue_channel_t *channel, allblue_custom_sink_t *sink);

struct driver {
    allblue_custom_sink_t *sink;
    allblue_channel_t *ch;
    allblue_watcher_t *queue;
    uint64_t self_id;
    atomic_size_t self_calls, bells;
    size_t states, parsed, closes, destroys;
    size_t lengths[16], writes;
    uint8_t seen[32];
    atomic_size_t seen_len;
    int fail_write;
};

static void await_count(atomic_size_t *count, size_t expected) {
    const struct timespec pause = {0, 1000000};
    for (unsigned i = 0; i < 2000 && atomic_load(count) < expected; ++i)
        nanosleep(&pause, NULL);
    assert(atomic_load(count) == expected);
}

static void bind_sink(void *ctx, allblue_custom_sink_t *sink) {
    assert(sink->struct_size >= sizeof(*sink));
    ((struct driver *)ctx)->sink = sink;
}
static size_t mtu(void *ctx) { (void)ctx; return 512; }
static uint8_t ready(void *ctx) { (void)ctx; return 1; }
static allblue_status_t write_packet(void *ctx, const uint8_t *bytes, size_t n, size_t *written) {
    struct driver *d = ctx;
    if (d->fail_write) { *written = 2; return ALLBLUE_ERR_IO; }
    assert(d->writes < 16);
    d->lengths[d->writes++] = n;
    allblue_custom_sink_push_data(d->sink, bytes, n);
    *written = n;
    return ALLBLUE_OK;
}
static allblue_status_t close_driver(void *ctx) {
    ((struct driver *)ctx)->closes++;
    return ALLBLUE_OK;
}
static void destroy(void *ctx) {
    struct driver *d = ctx;
    allblue_custom_sink_free(d->sink);
    d->destroys++;
}
static void capture(const uint8_t *bytes, size_t n, void *ctx) {
    struct driver *d = ctx;
    assert(d->seen_len + n <= sizeof(d->seen));
    memcpy(d->seen + d->seen_len, bytes, n);
    d->seen_len += n;
}
static void cancel_self(const uint8_t *bytes, size_t n, void *ctx) {
    struct driver *d = ctx;
    (void)bytes;
    (void)n;
    d->self_calls++;
    OK(allblue_channel_unwatch(d->ch, d->self_id));
}
static void state(int32_t value, void *ctx) {
    assert(value == ALLBLUE_STATE_DISCONNECTED);
    ((struct driver *)ctx)->states++;
}
static void bell(void *ctx) { ((struct driver *)ctx)->bells++; }
static void parse(const uint8_t *bytes, size_t n, int32_t *credits, int32_t *new_mtu, void *ctx) {
    assert(n == 2);
    *credits = bytes[0];
    *new_mtu = bytes[1];
    ((struct driver *)ctx)->parsed++;
}

static void packet(const uint8_t *bytes, size_t n, const char *service,
                   const char *characteristic, void *ctx) {
    atomic_size_t *calls = ctx;
    assert(!service && !characteristic);
    if (*calls == 0) assert(n == 2 && memcmp(bytes, "ab", n) == 0);
    else assert(*calls == 1 && n == 3 && memcmp(bytes, "cde", n) == 0);
    ++*calls;
}

static void flow_detail(const allblue_packet_detail_t *p, void *ctx) {
    atomic_size_t *count = ctx;
    assert(p->kind == (*count == 0 ? ALLBLUE_PACKET_FLOW_CONTROL : ALLBLUE_PACKET_DATA));
    assert(p->length == (*count == 0 ? 2u : 3u));
    assert(!p->remote_ip && !p->characteristic_uuid);
    ++*count;
}

static void packets(struct driver *d) {
    uint64_t id;
    atomic_size_t calls = 0;
    OK(allblue_channel_watch_packets(d->ch, packet, &calls, &id));
    allblue_custom_sink_push_flow_control(d->sink, (const uint8_t *)"credit", 6);
    allblue_custom_sink_push_data(d->sink, (const uint8_t *)"ab", 2);
    allblue_custom_sink_push_data(d->sink, (const uint8_t *)"cde", 3);
    await_count(&calls, 2);
    OK(allblue_channel_unwatch(d->ch, id));
    allblue_custom_sink_push_data(d->sink, (const uint8_t *)"f", 1);
    assert(calls == 2);
    OK(allblue_channel_clear_read_buffer(d->ch));
    atomic_size_t details = 0;
    OK(allblue_channel_watch_packet_details(d->ch, flow_detail, &details, &id));
    allblue_custom_sink_push_flow_control(d->sink, (const uint8_t *)"ab", 2);
    allblue_custom_sink_push_data(d->sink, (const uint8_t *)"cde", 3);
    await_count(&details, 2);
    OK(allblue_channel_unwatch(d->ch, id));
    assert(details == 2);
    uint8_t data[5];
    size_t read = 0;
    OK(allblue_channel_try_read(d->ch, data, sizeof(data), &read));
    assert(read == 3 && memcmp(data, "cde", read) == 0);
}

static void tee(struct driver *d) {
    uint64_t id;
    uint8_t buf[8];
    size_t n;
    OK(allblue_channel_watch(d->ch, capture, d, &id));
    OK(allblue_channel_watch(d->ch, cancel_self, d, &d->self_id));
    OK(allblue_watcher_open(d->ch, 4, bell, d, &d->queue));
    OK(allblue_channel_write(d->ch, (const uint8_t *)"old", 3, ALLBLUE_WRITE_SINGLE_PACKET));
    OK(allblue_channel_clear_read_buffer(d->ch));
    OK(allblue_channel_try_read(d->ch, buf, sizeof(buf), &n));
    assert(n == 0);
    OK(allblue_channel_write(d->ch, (const uint8_t *)"reply", 5, ALLBLUE_WRITE_DEFAULT));
    OK(allblue_channel_read_exact(d->ch, buf, 5, 1000));
    assert(memcmp(buf, "reply", 5) == 0);
    OK(allblue_watcher_try_read(d->queue, buf, sizeof(buf), &n));
    assert(n == 8 && memcmp(buf, "oldreply", 8) == 0);
    await_count(&d->seen_len, 8);
    await_count(&d->self_calls, 1);
    await_count(&d->bells, 1);
    assert(d->seen_len == 8 && memcmp(d->seen, buf, 8) == 0);
    assert(d->self_calls == 1 && d->bells == 1);
    OK(allblue_channel_unwatch(d->ch, id));
    allblue_watcher_close(d->queue);
}
static void writes(struct driver *d) {
    uint8_t job[515] = {0};
    uint8_t limits[] = {2, 2, 1}, credits[] = {1, 2}, custom[] = {2, 3};
    size_t i = d->writes;
    assert(allblue_channel_write(d->ch, job, sizeof(job), ALLBLUE_WRITE_SINGLE_PACKET)
           == ALLBLUE_ERR_PACKET_TOO_BIG);
    assert(strlen(allblue_last_error_message()) > 0);
    OK(allblue_channel_write(d->ch, job, sizeof(job), ALLBLUE_WRITE_CHUNKED));
    assert(d->lengths[i] == 512 && d->lengths[i+1] == 3);
    allblue_custom_sink_push_flow_control(d->sink, limits, sizeof(limits));
    allblue_custom_sink_push_flow_control(d->sink, credits, sizeof(credits));
    OK(allblue_channel_write(d->ch, job, sizeof(job), ALLBLUE_WRITE_IVT_FF03));
    assert(d->lengths[i+2] == 258 && d->lengths[i+3] == 257);

    allblue_custom_flow_t flow = {.struct_size = sizeof(flow), .initial_credits = 1,
                                  .initial_mtu = 2, .parse_fn = parse, .user_data = d};
    OK(allblue_channel_set_custom_flow(d->ch, &flow));
    OK(allblue_channel_write(d->ch, job, 2, ALLBLUE_WRITE_CUSTOM_FLOW));
    allblue_custom_sink_push_flow_control(d->sink, custom, sizeof(custom));
    OK(allblue_channel_write(d->ch, job, 5, ALLBLUE_WRITE_CUSTOM_FLOW));
    assert(d->lengths[i+4] == 2 && d->lengths[i+5] == 3 && d->lengths[i+6] == 2);
    OK(allblue_channel_set_custom_flow(d->ch, NULL));
    allblue_custom_sink_push_flow_control(d->sink, custom, sizeof(custom));
    assert(d->parsed == 1);
    assert(allblue_channel_write(d->ch, job, 1, ALLBLUE_WRITE_CUSTOM_FLOW) == ALLBLUE_ERR_UNSUPPORTED);
}
struct reader {
    allblue_channel_t *ch;
    pthread_mutex_t mutex;
    pthread_cond_t cv;
    int entered;
    struct timespec woke;
};
static void *read_until_close(void *ctx) {
    struct reader *r = ctx;
    uint8_t buf[1];
    pthread_mutex_lock(&r->mutex);
    r->entered = 1;
    pthread_cond_signal(&r->cv);
    pthread_mutex_unlock(&r->mutex);
    assert(allblue_channel_read_exact(r->ch, buf, 1, 3000) == ALLBLUE_ERR_DISCONNECTED);
    assert(clock_gettime(CLOCK_MONOTONIC, &r->woke) == 0);
    assert(strlen(allblue_last_error_message()) > 0);
    return NULL;
}
static void disconnect(struct driver *d) {
    struct reader r = {.ch = d->ch, .mutex = PTHREAD_MUTEX_INITIALIZER, .cv = PTHREAD_COND_INITIALIZER};
    pthread_t tid;
    struct timespec started, delay = {0, 5000000L};
    uint64_t state_id;
    size_t n;
    uint8_t buf;
    OK(allblue_channel_watch_state(d->ch, state, d, &state_id));
    OK(allblue_watcher_open(d->ch, 2, bell, d, &d->queue));
    allblue_custom_sink_push_data(d->sink, (const uint8_t *)"x", 1);
    OK(allblue_channel_clear_read_buffer(d->ch));
    assert(pthread_create(&tid, NULL, read_until_close, &r) == 0);
    pthread_mutex_lock(&r.mutex);
    while (!r.entered) pthread_cond_wait(&r.cv, &r.mutex);
    pthread_mutex_unlock(&r.mutex);
    nanosleep(&delay, NULL);
    assert(clock_gettime(CLOCK_MONOTONIC, &started) == 0);
    OK(allblue_channel_close(d->ch));
    assert(pthread_join(tid, NULL) == 0);
    int64_t elapsed = (r.woke.tv_sec - started.tv_sec) * INT64_C(1000000000)
                      + r.woke.tv_nsec - started.tv_nsec;
    assert(elapsed >= 0 && elapsed < 20000000);
    pthread_cond_destroy(&r.cv);
    pthread_mutex_destroy(&r.mutex);
    assert(allblue_channel_state(d->ch) == ALLBLUE_STATE_DISCONNECTED);
    OK(allblue_watcher_try_read(d->queue, &buf, 1, &n));
    assert(n == 1 && buf == 'x');
    assert(allblue_watcher_try_read(d->queue, &buf, 1, &n) == ALLBLUE_ERR_DISCONNECTED);
    OK(allblue_channel_close(d->ch));
    assert(d->closes == 1 && d->states == 1);
    allblue_watcher_close(d->queue);
}
static void found(const allblue_device_t *device, void *ctx) { (void)device; (void)ctx; }
static void discovery(void) {
    allblue_device_t *devices;
    allblue_discoverer_t *scan;
    allblue_discover_watcher_t *watcher;
    size_t count;
    OK(allblue_devices(ALLBLUE_TRANSPORT_ALL, NULL, NULL, &devices, &count));
    for (size_t i = 0; i < count; ++i) {
        assert(devices[i].id && devices[i].struct_size == sizeof(*devices));
        assert(devices[i].transport >= ALLBLUE_TRANSPORT_BLE && devices[i].transport <= ALLBLUE_TRANSPORT_SERIAL);
    }
    allblue_devices_free(devices, count);
    assert(allblue_devices(17, NULL, NULL, &devices, &count) == ALLBLUE_ERR_INVALID_ARG);
    OK(allblue_discover(ALLBLUE_TRANSPORT_ALL, NULL, found, NULL, &scan));
    allblue_discover_stop(scan);
    OK(allblue_discover_watcher_open(ALLBLUE_TRANSPORT_ALL, 0, NULL, NULL, &watcher));
    OK(allblue_discover_watcher_try_next(watcher, &devices));
    allblue_devices_free(devices, devices ? 1 : 0);
    allblue_discover_watcher_close(watcher);
}
void test_native(void);
void test_wifi_state(void);
int main(void) {
    alarm(10);
    assert(allblue_abi_version() == ALLBLUE_ABI_VERSION);
    assert(strlen(allblue_version_string()) > 0);
    test_native();
    test_wifi_state();
    discovery();
    struct driver d = {0};
    struct {
        allblue_custom_driver_vtable_t v1;
        uint64_t future;
    } table = {{0}, 0};
    table.v1 = (allblue_custom_driver_vtable_t){.struct_size = 4, .driver_ctx = &d,
        .on_bind_sink = bind_sink, .max_packet_size = mtu, .is_write_ready = ready,
        .write_packet = write_packet, .close = close_driver, .destroy = destroy};
    assert(allblue_open_custom(&table.v1, 0, 0, &d.ch) == ALLBLUE_ERR_INVALID_ARG && !d.ch);
    table.v1.struct_size = sizeof(table);
    OK(allblue_open_custom(&table.v1, 0, ALLBLUE_WRITE_CHUNKED, &d.ch));
    assert(allblue_channel_state(d.ch) == ALLBLUE_STATE_CONNECTED);
    assert(allblue_channel_max_packet_size(d.ch) == 512);
    packets(&d);
    tee(&d);
    writes(&d);
    size_t progress = 0;
    d.fail_write = 1;
    assert(allblue_channel_write_report(d.ch, (const uint8_t *)"xyz", 3, ALLBLUE_WRITE_CHUNKED, &progress) == ALLBLUE_ERR_IO);
    assert(progress == 2);
    d.fail_write = 0;
    test_parser_drain(d.ch, d.sink);
    disconnect(&d);
    allblue_channel_free(d.ch);
    assert(d.destroys == 1);
    return 0;
}
