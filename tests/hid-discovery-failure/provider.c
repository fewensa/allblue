/* A test-only HID provider. Registration succeeds before the first read fails.
 * Link the real standalone library for unrelated HID functions. */
#include <allblue/allblue_hid.h>

const char *allblue_hid_last_error_message(void) {
    return "HID arrival monitor failed";
}

struct allblue_hid_discover_watcher { int unused; };
struct allblue_hid_discoverer { int unused; };

allblue_hid_status_t allblue_hid_discover_watcher_open(
    size_t capacity, allblue_hid_doorbell_fn ready, void *ctx, allblue_hid_discover_watcher_t **out) {
    static allblue_hid_discover_watcher_t watcher;
    (void)capacity;
    *out = &watcher;
    ready(ctx);
    return ALLBLUE_HID_OK;
}

allblue_hid_status_t allblue_hid_discover_watcher_try_next(
    allblue_hid_discover_watcher_t *watcher, allblue_hid_info_t **out) {
    (void)watcher;
    *out = NULL;
    return ALLBLUE_HID_ERR_IO;
}

void allblue_hid_discover_watcher_close(allblue_hid_discover_watcher_t *watcher) {
    (void)watcher;
}

allblue_hid_status_t allblue_hid_discover(allblue_hid_filter_fn filter, allblue_hid_discover_fn notify,
                                          void *ctx, allblue_hid_discoverer_t **out) {
    static allblue_hid_discoverer_t registration;
    (void)filter;
    (void)notify;
    (void)ctx;
    *out = &registration;
    return ALLBLUE_HID_OK;
}

allblue_hid_status_t allblue_hid_discover_status(const allblue_hid_discoverer_t *registration) {
    (void)registration;
    return ALLBLUE_HID_ERR_IO;
}

void allblue_hid_discover_stop(allblue_hid_discoverer_t *registration) {
    (void)registration;
}
