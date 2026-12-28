#include <allblue/allblue.h>
#include <allblue/allblue_ohos.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <time.h>

static atomic_int classic_entered;
static atomic_int classic_released;
static atomic_int stop_entered;
static atomic_int stop_released;
static atomic_int completed_stops;

void fixture_own(void *, void *, void (*)(void *));
void allblue_dart_bell(void *);

static void release_scan(void *handle) { allblue_discover_stop(handle); }
static void release_queue(void *handle) { allblue_discover_watcher_close(handle); }

int32_t allblue_dart_classic(uint8_t cached, allblue_doorbell_fn complete,
        allblue_discover_fn callback, void *ctx, allblue_discoverer_t **out) {
    int32_t result = allblue_discover_classic(cached, complete, NULL, callback, ctx, out);
    if (!result) fixture_own(ctx, *out, release_scan);
    return result;
}

int32_t allblue_dart_discovery(int32_t transport, size_t capacity, uint8_t interactive,
        const struct allblue_open_control_t *control, void *ctx, allblue_discover_watcher_t **out) {
    int32_t result = allblue_discover_watcher_open_with_access(transport, capacity, interactive,
        control, allblue_dart_bell, ctx, out);
    if (!result) fixture_own(ctx, *out, release_queue);
    return result;
}

static int wait_for_release(atomic_int *released) {
    const struct timespec pause = {.tv_nsec = 1000000};
    for (int i = 0; i < 5000 && !atomic_load(released); ++i) {
        nanosleep(&pause, NULL);
    }
    return atomic_load(released);
}

static void wait_for_stop(void) {
    atomic_store(&stop_entered, 1);
    if (wait_for_release(&stop_released)) atomic_fetch_add(&completed_stops, 1);
}

void allblue_fixture_prepare_stop(void) {
    atomic_store(&stop_entered, 0);
    atomic_store(&stop_released, 0);
}

int32_t allblue_fixture_stop_entered(void) { return atomic_load(&stop_entered); }
void allblue_fixture_release_stop(void) { atomic_store(&stop_released, 1); }
int32_t allblue_fixture_completed_stops(void) { return atomic_load(&completed_stops); }

int32_t allblue_ohos_register_host(const allblue_ohos_host_vtable_t *host) {
    (void)host;
    return 0;
}

void allblue_fixture_prepare_classic(void) {
    atomic_store(&classic_entered, 0);
    atomic_store(&classic_released, 0);
}

int32_t allblue_fixture_classic_entered(void) { return atomic_load(&classic_entered); }
void allblue_fixture_release_classic(void) { atomic_store(&classic_released, 1); }

allblue_status_t allblue_discover_classic(uint8_t cached, allblue_doorbell_fn complete,
        allblue_device_filter_fn filter, allblue_discover_fn on_device,
        void *ctx, allblue_discoverer_t **out) {
    (void)cached; (void)filter;
    atomic_store(&classic_entered, 1);
    if (!wait_for_release(&classic_released)) return ALLBLUE_ERR_BUSY;
    *out = malloc(1);
    if (!*out) return ALLBLUE_ERR_INTERNAL;
    const allblue_device_t device = {.id = "classic", .transport = ALLBLUE_TRANSPORT_CLASSIC};
    on_device(&device, ctx);
    complete(ctx);
    return 0;
}

void allblue_discover_stop(allblue_discoverer_t *scan) {
    wait_for_stop();
    free(scan);
}

allblue_status_t allblue_open_control_new(const struct allblue_open_retry_t *retry,
        struct allblue_open_control_t **out) {
    (void)retry;
    *out = malloc(1);
    return *out ? 0 : ALLBLUE_ERR_INTERNAL;
}

void allblue_open_control_cancel(const struct allblue_open_control_t *control) { (void)control; }
void allblue_open_control_free(struct allblue_open_control_t *control) { free(control); }

allblue_status_t allblue_discover_watcher_open(int32_t transport, size_t capacity,
        allblue_doorbell_fn notify, void *ctx, allblue_discover_watcher_t **out) {
    (void)transport; (void)capacity; (void)notify; (void)ctx; (void)out;
    return ALLBLUE_ERR_BUSY;
}

struct fixture_watcher {
    uint8_t pending;
    allblue_doorbell_fn notify;
    void *context;
};

allblue_status_t allblue_discover_watcher_open_with_access(int32_t transport, size_t capacity,
        uint8_t interactive, const struct allblue_open_control_t *control,
        allblue_doorbell_fn notify, void *ctx, allblue_discover_watcher_t **out) {
    (void)transport; (void)capacity; (void)control;
    struct fixture_watcher *watcher = malloc(sizeof(*watcher));
    if (!watcher) return ALLBLUE_ERR_INTERNAL;
    *watcher = (struct fixture_watcher){interactive ? 2 : 1, notify, ctx};
    *out = (allblue_discover_watcher_t *)watcher;
    notify(ctx);
    return 0;
}

allblue_status_t allblue_discover_watcher_try_next(allblue_discover_watcher_t *watcher,
        allblue_device_t **out) {
    static allblue_device_t passive = {.id = "passive", .transport = ALLBLUE_TRANSPORT_BLE};
    static allblue_device_t interactive = {.id = "interactive", .transport = ALLBLUE_TRANSPORT_BLE};
    struct fixture_watcher *fixture = (struct fixture_watcher *)watcher;
    *out = fixture->pending == 1 ? &passive : (fixture->pending == 2 ? &interactive : NULL);
    fixture->pending = 0;
    return 0;
}

void allblue_discover_watcher_close(allblue_discover_watcher_t *watcher) {
    struct fixture_watcher *fixture = (struct fixture_watcher *)watcher;
    wait_for_stop();
    fixture->notify(fixture->context);
    free(fixture);
}
