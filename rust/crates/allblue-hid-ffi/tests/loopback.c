#include <allblue/allblue_hid.h>
#include <assert.h>
#include <pthread.h>
#include <stdint.h>
#include <string.h>
#include <unistd.h>

struct fixture {
    allblue_hid_input_sink_t *sink;
    allblue_hid_device_t *dev;
    pthread_mutex_t lock;
    pthread_cond_t changed;
    unsigned watched, bells, destroyed, entered, release, cancelling, cancelled;
    uint64_t watch;
    uint8_t feature_id, feature;
    int close_device;
};

static void bind_sink(void *p, allblue_hid_input_sink_t *sink) {
    ((struct fixture *)p)->sink = sink;
}
static int32_t write_output(void *p, uint8_t id, const uint8_t *data, size_t n, size_t *sent) {
    int32_t status = allblue_hid_input_sink_push(((struct fixture *)p)->sink, id, data, n);
    *sent = status == 0 ? n : 0;
    return status;
}
static int32_t send_feature(void *p, uint8_t id, const uint8_t *data, size_t n) {
    struct fixture *f = p;
    if (n != 1) return ALLBLUE_HID_ERR_INVALID_ARG;
    f->feature_id = id;
    f->feature = data[0];
    return 0;
}
static int32_t get_feature(void *p, uint8_t id, uint8_t *buf, size_t cap, size_t *n) {
    struct fixture *f = p;
    if (!cap || id != f->feature_id) return ALLBLUE_HID_ERR_INVALID_ARG;
    buf[0] = f->feature;
    *n = 1;
    return 0;
}
static void destroy(void *p) {
    struct fixture *f = p;
    allblue_hid_input_sink_free(f->sink);
    ++f->destroyed;
}
static void watch(uint8_t id, const uint8_t *data, size_t n, void *p) {
    struct fixture *f = p;
    assert(n == 2 && data[0] == 0 && data[1] == id);
    pthread_mutex_lock(&f->lock);
    ++f->watched;
    pthread_cond_broadcast(&f->changed);
    pthread_mutex_unlock(&f->lock);
}
static void bell(void *p) {
    struct fixture *f = p;
    pthread_mutex_lock(&f->lock);
    ++f->bells;
    pthread_cond_broadcast(&f->changed);
    pthread_mutex_unlock(&f->lock);
}
static void blocked(uint8_t id, const uint8_t *data, size_t n, void *p) {
    struct fixture *f = p;
    (void)id; (void)data; (void)n;
    pthread_mutex_lock(&f->lock);
    f->entered = 1;
    pthread_cond_broadcast(&f->changed);
    while (!f->release) pthread_cond_wait(&f->changed, &f->lock);
    pthread_mutex_unlock(&f->lock);
}
static void *cancel(void *p) {
    struct fixture *f = p;
    pthread_mutex_lock(&f->lock);
    f->cancelling = 1;
    pthread_cond_broadcast(&f->changed);
    pthread_mutex_unlock(&f->lock);
    assert((f->close_device ? allblue_hid_close(f->dev) : allblue_hid_unwatch(f->dev, f->watch)) == 0);
    pthread_mutex_lock(&f->lock);
    assert(f->release);
    f->cancelled = 1;
    pthread_mutex_unlock(&f->lock);
    return NULL;
}
static void wait_for(struct fixture *f, unsigned *field, unsigned n) {
    pthread_mutex_lock(&f->lock);
    while (*field < n) pthread_cond_wait(&f->changed, &f->lock);
    pthread_mutex_unlock(&f->lock);
}
static void *read_disconnected(void *p) {
    struct fixture *f = p;
    uint8_t id, buf[2];
    size_t n;
    pthread_mutex_lock(&f->lock);
    f->entered = 1;
    pthread_cond_broadcast(&f->changed);
    pthread_mutex_unlock(&f->lock);
    assert(allblue_hid_read_input_report(f->dev, &id, buf, sizeof(buf), -1, &n) ==
           ALLBLUE_HID_ERR_DISCONNECTED);
    return NULL;
}
static void exercise(int close_device) {
    struct fixture f = {.lock = PTHREAD_MUTEX_INITIALIZER, .changed = PTHREAD_COND_INITIALIZER,
                        .close_device = close_device};
    allblue_hid_custom_vtable_t table = {
        .struct_size = sizeof(table), .user_data = &f, .bind = bind_sink, .write_output = write_output,
        .send_feature = send_feature, .get_feature = get_feature, .destroy = destroy};
    allblue_hid_watcher_t *queue = NULL;
    --table.struct_size;
    assert(allblue_hid_open_custom(&table, &f.dev) == ALLBLUE_HID_ERR_INVALID_ARG && !f.dev);
    assert(strlen(allblue_hid_last_error_message()) > 0);
    ++table.struct_size;
    assert(allblue_hid_open_custom(&table, &f.dev) == 0);
    assert(allblue_hid_watch_input_reports(f.dev, watch, &f, &f.watch) == 0);
    assert(allblue_hid_watcher_open(f.dev, 4, bell, &f, &queue) == 0);
    size_t n = 0;
    uint8_t buf[8], got;
    for (unsigned i = 0; i < 2; ++i) {
        uint8_t id = (uint8_t)(2 * i), payload[] = {0, id};
        assert(allblue_hid_write_output_report(f.dev, id, payload, 2, &n) == 0 && n == 2);
        wait_for(&f, &f.watched, i + 1);
        wait_for(&f, &f.bells, i + 1);
        assert(allblue_hid_read_input_report(f.dev, &got, buf, 1, 0, &n) == ALLBLUE_HID_ERR_PACKET_TOO_BIG);
        if (id == 0) {
            assert(allblue_hid_clear_read_buffer(f.dev) == 0);
            assert(allblue_hid_read_input_report(f.dev, &got, buf, sizeof(buf), 0, &n) == ALLBLUE_HID_ERR_TIMEOUT);
        } else {
            assert(allblue_hid_read_input_report(f.dev, &got, buf, sizeof(buf), 1000, &n) == 0);
            assert(got == id && n == 2 && memcmp(buf, payload, n) == 0);
        }
        assert(allblue_hid_watcher_try_read(queue, &got, buf, 1, &n) == ALLBLUE_HID_ERR_PACKET_TOO_BIG);
        assert(allblue_hid_watcher_try_read(queue, &got, buf, sizeof(buf), &n) == 0);
        assert(got == id && n == 2 && memcmp(buf, payload, n) == 0);
        assert(allblue_hid_send_feature_report(f.dev, id, &id, 1) == 0);
        assert(allblue_hid_get_feature_report(f.dev, id, buf, sizeof(buf), &n) == 0 && n == 1 && buf[0] == id);
    }
    assert(allblue_hid_unwatch(f.dev, f.watch) == 0);
    allblue_hid_watcher_close(queue);
    assert(allblue_hid_watch_input_reports(f.dev, blocked, &f, &f.watch) == 0);
    assert(allblue_hid_input_sink_push(f.sink, 0, NULL, 0) == 0);
    wait_for(&f, &f.entered, 1);
    pthread_t thread;
    assert(pthread_create(&thread, NULL, cancel, &f) == 0);
    wait_for(&f, &f.cancelling, 1);
    pthread_mutex_lock(&f.lock);
    assert(!f.cancelled);
    f.release = 1;
    pthread_cond_broadcast(&f.changed);
    pthread_mutex_unlock(&f.lock);
    assert(pthread_join(thread, NULL) == 0 && f.cancelled);
    if (!close_device) {
        assert(allblue_hid_clear_read_buffer(f.dev) == 0);
        f.entered = 0;
        assert(pthread_create(&thread, NULL, read_disconnected, &f) == 0);
        wait_for(&f, &f.entered, 1);
        assert(allblue_hid_input_sink_disconnect(f.sink) == 0);
        assert(pthread_join(thread, NULL) == 0);
    }
    assert(allblue_hid_close(f.dev) == 0);
    assert(allblue_hid_input_sink_push(f.sink, 0, NULL, 0) == ALLBLUE_HID_ERR_DISCONNECTED);
    allblue_hid_free(f.dev);
    assert(f.destroyed == 1);
    pthread_cond_destroy(&f.changed);
    pthread_mutex_destroy(&f.lock);
}
static void on_device(const allblue_hid_info_t *info, void *ctx) {
    (void)ctx;
    assert(info && info->struct_size == sizeof(*info) && info->path);
}
int main(void) {
    alarm(20);
    allblue_hid_open_control_t *control = NULL;
    allblue_hid_open_retry_t retry = {sizeof(retry), 2, 300, 8000};
    uint32_t remaining = 0;
    allblue_hid_device_t *device = NULL;
    assert(allblue_hid_open_control_new(&retry, &control) == ALLBLUE_HID_OK);
    assert(allblue_hid_open_control_remaining(control, &remaining) == 0 && remaining > 0 && remaining <= 8000);
    allblue_hid_open_control_cancel(control);
    assert(allblue_hid_open_with_control("missing", control, &device) == ALLBLUE_HID_ERR_CANCELLED && !device);
    assert(allblue_hid_open_control_remaining(control, &remaining) == ALLBLUE_HID_ERR_CANCELLED && remaining == 0);
    allblue_hid_open_control_free(control);
    retry.struct_size = sizeof(uint32_t);
    assert(allblue_hid_open_control_new(&retry, &control) == ALLBLUE_HID_ERR_INVALID_ARG && !control);
    assert(allblue_hid_open_control_new(NULL, &control) == 0);
    assert(allblue_hid_open_control_remaining(control, &remaining) == 0 && remaining == UINT32_MAX);
    allblue_hid_open_control_free(control);
    exercise(0);
    exercise(1);
    allblue_hid_info_t *list = NULL;
    size_t count = 0;
    assert(allblue_hid_devices(NULL, NULL, &list, &count) == 0);
    allblue_hid_devices_free(list, count);
    allblue_hid_discovery_state_watcher_t *state = NULL;
    int32_t event = -1;
    assert(allblue_hid_watch_discovery_state(&state) == 0);
    assert(allblue_hid_discovery_state_next(state, 0, &event) == 0 && event == 0);
    allblue_hid_discoverer_t *discovery = NULL;
    assert(allblue_hid_discover(NULL, on_device, NULL, &discovery) == 0);
    assert(allblue_hid_discovery_state_next(state, 0, &event) == 0 && event == 1);
    assert(allblue_hid_discover_status(discovery) == 0);
    allblue_hid_discover_watcher_t *queue = NULL;
    assert(allblue_hid_discover_watcher_open(4, NULL, NULL, &queue) == 0);
    list = NULL;
    assert(allblue_hid_discover_watcher_try_next(queue, &list) == 0);
    allblue_hid_devices_free(list, 1);
    allblue_hid_discover_stop(discovery);
    uint8_t active = 0;
    assert(allblue_hid_is_discovering(&active) == 0 && active == 1);
    allblue_hid_discover_watcher_close(queue);
    assert(allblue_hid_discovery_state_next(state, 1, &event) == 0 && event == 0);
    allblue_hid_discovery_state_stop(state);
    assert(allblue_hid_discovery_state_next(state, 1, &event) == 0 && event == -1);
    allblue_hid_discovery_state_free(state);
    return 0;
}
