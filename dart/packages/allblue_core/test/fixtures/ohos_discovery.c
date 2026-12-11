#include <allblue/allblue.h>
#include <allblue/allblue_ohos.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <time.h>

static atomic_int classic_entered;
static atomic_int classic_released;
static atomic_int classic_stops;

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
int32_t allblue_fixture_classic_stops(void) { return atomic_load(&classic_stops); }

allblue_status_t allblue_discover_classic(uint8_t cached, allblue_doorbell_fn complete,
        allblue_device_filter_fn filter, allblue_discover_fn on_device,
        void *ctx, allblue_discoverer_t **out) {
    (void)cached; (void)filter;
    atomic_store(&classic_entered, 1);
    const struct timespec pause = {.tv_nsec = 1000000};
    for (int i = 0; i < 5000 && !atomic_load(&classic_released); ++i) {
        nanosleep(&pause, NULL);
    }
    if (!atomic_load(&classic_released)) return ALLBLUE_ERR_BUSY;
    *out = malloc(1);
    if (!*out) return ALLBLUE_ERR_INTERNAL;
    const allblue_device_t device = {.id = "classic", .transport = ALLBLUE_TRANSPORT_CLASSIC};
    on_device(&device, ctx);
    complete(ctx);
    return 0;
}

void allblue_discover_stop(allblue_discoverer_t *scan) {
    free(scan);
    atomic_fetch_add(&classic_stops, 1);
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

allblue_status_t allblue_discover_watcher_open_with_access(int32_t transport, size_t capacity,
        uint8_t interactive, const struct allblue_open_control_t *control,
        allblue_doorbell_fn notify, void *ctx, allblue_discover_watcher_t **out) {
    (void)transport; (void)capacity; (void)control; (void)notify; (void)ctx;
    uint8_t *pending = malloc(1);
    if (!pending) return ALLBLUE_ERR_INTERNAL;
    *pending = interactive ? 2 : 1;
    *out = (allblue_discover_watcher_t *)pending;
    return 0;
}

allblue_status_t allblue_discover_watcher_try_next(allblue_discover_watcher_t *watcher,
        allblue_device_t **out) {
    static allblue_device_t passive = {.id = "passive", .transport = ALLBLUE_TRANSPORT_BLE};
    static allblue_device_t interactive = {.id = "interactive", .transport = ALLBLUE_TRANSPORT_BLE};
    uint8_t *pending = (uint8_t *)watcher;
    *out = *pending == 1 ? &passive : (*pending == 2 ? &interactive : NULL);
    *pending = 0;
    return 0;
}

void allblue_discover_watcher_close(allblue_discover_watcher_t *watcher) { free(watcher); }
