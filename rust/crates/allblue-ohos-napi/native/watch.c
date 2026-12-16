#include "sdk.h"
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <time.h>

typedef enum {
    DISCOVER, CLASSIC_DISCOVER, NET_DISCOVER, WATCH, WATCH_STATE, DISCOVERY_STATE, BLE_MTU, BLE_ADAPTER,
    HID_DISCOVER, HID_WATCH, HID_DISCOVERY_STATE,
} WatchKind;

static const struct { const char *name; WatchKind kind; } watches[] = {
    {"discoverNet", NET_DISCOVER}, {"discover", DISCOVER}, {"watch", WATCH}, {"watchState", WATCH_STATE},
    {"watchDiscoveryState", DISCOVERY_STATE}, {"watchBleMtu", BLE_MTU}, {"watchBleAdapterState", BLE_ADAPTER},
    {"hidDiscover", HID_DISCOVER}, {"hidWatchInputReports", HID_WATCH}, {"hidWatchDiscoveryState", HID_DISCOVERY_STATE},
};

typedef struct {
    pthread_mutex_t lock;
    pthread_mutex_t operation;
    atomic_uint refs;
    atomic_bool stopped;
    napi_threadsafe_function notify;
    bool cleaned;
    bool started;
    bool polling;
    bool interactive;
    bool include_cached;
    WatchKind kind;
    int32_t transport;
    size_t capacity;
    Resource *target;
    Resource *control;
    NetDiscovery *net;
    uint64_t watch_id;
    void *observer;
    pthread_t thread;
} Subscription;

typedef struct {
    WatchKind kind;
    int status;
    bool end;
    int32_t number;
    allblue_ble_mtu_t mtu;
    allblue_packet_detail_t packet;
    allblue_device_t *device;
    allblue_hid_info_t *hid_device;
    NetRecord *net;
    allblue_device_t classic;
    char text[4][128];
    size_t length;
    uint8_t bytes[];
} Event;

static void release_sub(Subscription *sub) {
    if (atomic_fetch_sub_explicit(&sub->refs, 1, memory_order_acq_rel) != 1) return;
    pthread_mutex_destroy(&sub->operation);
    pthread_mutex_destroy(&sub->lock);
    free(sub);
}

static void cleanup_sub(void *context) {
    Subscription *sub = context;
    atomic_store_explicit(&sub->stopped, true, memory_order_release);
    pthread_mutex_lock(&sub->lock);
    sub->cleaned = true;
    napi_threadsafe_function notify = sub->notify;
    sub->notify = NULL;
    pthread_mutex_unlock(&sub->lock);
    if (notify) napi_release_threadsafe_function(notify, napi_tsfn_abort);
}

static void finalize_sub(napi_env env, void *data, void *hint) {
    (void)hint;
    Subscription *sub = data;
    if (env && !sub->cleaned) napi_remove_env_cleanup_hook(env, cleanup_sub, sub);
    release_sub(sub);
}

static void free_event(Event *event) {
    if (event->device) allblue_devices_free(event->device, 1);
    ab_net_record_free(event->net);
    if (event->hid_device) allblue_hid_devices_free(event->hid_device, 1);
    free(event);
}

static void call_event(napi_env env, napi_value callback, void *context, void *data) {
    (void)context;
    Event *event = data;
    if (env && callback) {
        napi_value object = NULL;
        napi_value value = NULL;
        const char *kind = "data";
        if (event->status) {
            kind = "error";
            value = ab_error(env, event->status, event->text[0]);
        } else if (event->end) {
            kind = "end";
        } else {
            switch (event->kind) {
            case DISCOVER: value = ab_device(env, event->device); break;
            case CLASSIC_DISCOVER: value = ab_device(env, &event->classic); break;
            case NET_DISCOVER: value = ab_net_record_value(env, event->net); break;
            case HID_DISCOVER: value = ab_hid_device(env, event->hid_device); break;
            case WATCH: value = ab_packet(env, &event->packet); break;
            case HID_WATCH: value = ab_hid_report(env, event->number, event->bytes, event->length); break;
            case WATCH_STATE: case BLE_ADAPTER: value = ab_int(env, event->number); break;
            case DISCOVERY_STATE: case HID_DISCOVERY_STATE: value = ab_bool(env, event->number != 0); break;
            case BLE_MTU: value = ab_mtu(env, event->mtu); break;
            }
        }
        if (napi_create_object(env, &object) == napi_ok) {
            napi_set_named_property(env, object, "kind", ab_text(env, kind, NAPI_AUTO_LENGTH));
            if (value) napi_set_named_property(env, object, event->status ? "error" : "value", value);
            napi_call_function(env, ab_undefined(env), callback, 1, &object, NULL);
        }
    }
    free_event(event);
}

static Event *event_new(Subscription *sub, const uint8_t *bytes, size_t length) {
    if (length > ALLBLUE_NAPI_MAX_COPY || atomic_load_explicit(&sub->stopped, memory_order_acquire)) return NULL;
    Event *event = calloc(1, sizeof(*event) + length);
    if (event) {
        event->kind = sub->kind;
        event->length = length;
        if (length) memcpy(event->bytes, bytes, length);
    }
    return event;
}

static void emit(Subscription *sub, Event *event) {
    if (!event) return;
    pthread_mutex_lock(&sub->lock);
    napi_status result = napi_closing;
    if (sub->notify && !atomic_load_explicit(&sub->stopped, memory_order_acquire)) {
        result = napi_call_threadsafe_function(sub->notify, event, napi_tsfn_nonblocking);
        if (result == napi_closing) sub->notify = NULL;
    }
    pthread_mutex_unlock(&sub->lock);
    if (result != napi_ok) free_event(event);
}

static void on_packet(const allblue_packet_detail_t *packet, void *data) {
    Subscription *sub = data;
    Event *event = event_new(sub, packet->data, packet->length);
    if (!event) return;
    event->packet = *packet;
    event->packet.data = event->bytes;
    const char *storage[] = {packet->service_uuid, packet->characteristic_uuid, packet->remote_ip, packet->source};
    const char **fields[] = {&event->packet.service_uuid, &event->packet.characteristic_uuid,
        &event->packet.remote_ip, &event->packet.source};
    for (size_t i = 0; i < sizeof(fields) / sizeof(fields[0]); i++) {
        if (storage[i]) {
            snprintf(event->text[i], sizeof(event->text[i]), "%s", storage[i]);
            *fields[i] = event->text[i];
        }
    }
    emit(sub, event);
}

static void on_end(void *data) {
    Subscription *sub = data;
    Event *event = event_new(sub, NULL, 0);
    if (event) event->end = true;
    emit(sub, event);
}

static void on_state(int32_t state, void *data) {
    Subscription *sub = data;
    Event *event = event_new(sub, NULL, 0);
    if (event) event->number = state;
    emit(sub, event);
}

static void on_hid(uint8_t id, const uint8_t *bytes, size_t length, void *data) {
    Subscription *sub = data;
    Event *event = event_new(sub, bytes, length);
    if (event) event->number = id;
    emit(sub, event);
}

static void on_classic(const allblue_device_t *device, void *data) {
    Subscription *sub = data;
    Event *event = event_new(sub, NULL, 0);
    if (!event) return;
    event->classic.struct_size = sizeof(event->classic);
    event->classic.transport = ALLBLUE_TRANSPORT_CLASSIC;
    event->classic.rssi = device->rssi;
    event->classic.connectable = device->connectable;
    event->classic.paired = device->paired;
    event->classic.interface_number = -1;
    if (device->id) {
        snprintf(event->text[0], sizeof(event->text[0]), "%s", device->id);
        event->classic.id = event->text[0];
    }
    if (device->name) {
        snprintf(event->text[1], sizeof(event->text[1]), "%s", device->name);
        event->classic.name = event->text[1];
    }
    emit(sub, event);
}

static void on_net(const allblue_net_detail_t *detail, void *data) {
    Subscription *sub = data;
    Event *event = event_new(sub, NULL, 0);
    if (!event) return;
    event->net = ab_net_record_copy(detail);
    if (event->net) emit(sub, event);
    else free_event(event);
}

static void on_net_complete(int32_t status, const char *why, void *data) {
    Subscription *sub = data;
    Event *event = event_new(sub, NULL, 0);
    if (!event) return;
    event->end = true;
    event->status = status;
    if (why) snprintf(event->text[0], sizeof(event->text[0]), "%s", why);
    emit(sub, event);
}

int ab_subscription_accept_udp(void *data) {
    Subscription *sub = data;
    pthread_mutex_lock(&sub->operation);
    int status = sub->kind == NET_DISCOVER && sub->started ? allblue_net_accept_udp(sub->observer) : ALLBLUE_ERR_INVALID_ARG;
    pthread_mutex_unlock(&sub->operation);
    return status;
}

static void *poll_subscription(void *data) {
    Subscription *sub = data;
    const struct timespec delay = {.tv_nsec = 25 * 1000 * 1000};
    while (!atomic_load_explicit(&sub->stopped, memory_order_acquire)) {
        Event *event = event_new(sub, NULL, 0);
        if (!event) break;
        bool ready = true;
        switch (sub->kind) {
        case DISCOVER:
            event->status = allblue_discover_watcher_try_next(sub->observer, &event->device);
            ready = event->device != NULL;
            break;
        case HID_DISCOVER:
            event->status = allblue_hid_discover_watcher_try_next(sub->observer, &event->hid_device);
            ready = event->hid_device != NULL;
            break;
        case DISCOVERY_STATE:
            event->status = allblue_discovery_state_next(sub->observer, 0, &event->number);
            ready = event->number >= 0;
            break;
        case HID_DISCOVERY_STATE:
            event->status = allblue_hid_discovery_state_next(sub->observer, 0, &event->number);
            ready = event->number >= 0;
            break;
        case BLE_ADAPTER: event->status = allblue_ble_adapter_state_next(sub->observer, UINT32_MAX, &event->number); break;
        case BLE_MTU: event->status = allblue_ble_mtu_next(sub->observer, UINT32_MAX, &event->mtu); break;
        default: ready = false; break;
        }
        if (event->status == ALLBLUE_ERR_TIMEOUT || (!event->status && !ready)) {
            free_event(event);
            nanosleep(&delay, NULL);
        } else if (event->status) {
            const char *message = sub->kind >= HID_DISCOVER ? allblue_hid_last_error_message() : allblue_last_error_message();
            snprintf(event->text[0], sizeof(event->text[0]), "%s", message && *message ? message : "ALLBlue subscription failed");
            emit(sub, event);
            break;
        } else {
            emit(sub, event);
        }
    }
    return NULL;
}

void ab_subscription_stop(void *data) {
    Subscription *sub = data;
    atomic_store_explicit(&sub->stopped, true, memory_order_release);
    if (sub->polling) {
        if (sub->kind == BLE_ADAPTER || sub->kind == BLE_MTU)
            allblue_ble_observer_cancel(sub->observer);
        pthread_join(sub->thread, NULL);
        sub->polling = false;
    }
    pthread_mutex_lock(&sub->operation);
    if (!sub->started) {
        pthread_mutex_unlock(&sub->operation);
        return;
    }
    sub->started = false;
    switch (sub->kind) {
    case WATCH: case WATCH_STATE: allblue_channel_unwatch(sub->target->raw, sub->watch_id); break;
    case HID_WATCH: allblue_hid_unwatch(sub->target->raw, sub->watch_id); break;
    case DISCOVER: allblue_discover_watcher_close(sub->observer); break;
    case CLASSIC_DISCOVER: case NET_DISCOVER: allblue_discover_stop(sub->observer); break;
    case HID_DISCOVER: allblue_hid_discover_watcher_close(sub->observer); break;
    case DISCOVERY_STATE: allblue_discovery_state_free(sub->observer); break;
    case HID_DISCOVERY_STATE: allblue_hid_discovery_state_free(sub->observer); break;
    case BLE_MTU: case BLE_ADAPTER: allblue_ble_observer_free(sub->observer); break;
    }
    pthread_mutex_unlock(&sub->operation);
}

void ab_subscription_close(void *data) {
    Subscription *sub = data;
    ab_subscription_stop(sub);
    pthread_mutex_lock(&sub->lock);
    napi_threadsafe_function notify = sub->notify;
    sub->notify = NULL;
    pthread_mutex_unlock(&sub->lock);
    if (notify) napi_release_threadsafe_function(notify, napi_tsfn_abort);
    ab_resource_release(sub->target);
    ab_resource_release(sub->control);
    ab_net_discovery_free(sub->net);
    release_sub(sub);
}

int ab_subscription_start(void *data) {
    Subscription *sub = data;
    if (atomic_load_explicit(&sub->stopped, memory_order_acquire)) return ALLBLUE_ERR_CANCELLED;
    int status = ALLBLUE_OK;
    switch (sub->kind) {
    case DISCOVER: {
        allblue_discover_watcher_t *observer = NULL;
        status = allblue_discover_watcher_open_with_access(sub->transport, sub->capacity, sub->interactive,
            sub->control ? sub->control->raw : NULL, NULL, NULL, &observer);
        sub->observer = observer;
        break;
    }
    case CLASSIC_DISCOVER:
    case NET_DISCOVER: {
        allblue_discoverer_t *observer = NULL;
        status = sub->kind == CLASSIC_DISCOVER
            ? allblue_discover_classic(sub->include_cached, on_end, NULL, on_classic, sub, &observer)
            : ab_net_discovery_start(sub->net, on_net, on_net_complete, sub, &observer);
        sub->observer = observer;
        break;
    }
    case HID_DISCOVER: {
        allblue_hid_discover_watcher_t *observer = NULL;
        status = allblue_hid_discover_watcher_open(sub->capacity, NULL, NULL, &observer);
        sub->observer = observer;
        break;
    }
    case DISCOVERY_STATE: {
        allblue_discovery_state_watcher_t *observer = NULL;
        status = allblue_watch_discovery_state(sub->transport, &observer);
        sub->observer = observer;
        break;
    }
    case HID_DISCOVERY_STATE: {
        allblue_hid_discovery_state_watcher_t *observer = NULL;
        status = allblue_hid_watch_discovery_state(&observer);
        sub->observer = observer;
        break;
    }
    case WATCH:
        status = allblue_channel_watch_packet_details_with_end(sub->target->raw, on_packet, on_end, sub, &sub->watch_id);
        break;
    case WATCH_STATE: status = allblue_channel_watch_state(sub->target->raw, on_state, sub, &sub->watch_id); break;
    case BLE_MTU: case BLE_ADAPTER: {
        allblue_ble_observer_t *observer = NULL;
        status = sub->kind == BLE_MTU ? allblue_ble_watch_mtu(sub->target->raw, &observer)
            : allblue_ble_watch_adapter_state(&observer);
        sub->observer = observer;
        break;
    }
    case HID_WATCH: status = allblue_hid_watch_input_reports(sub->target->raw, on_hid, sub, &sub->watch_id); break;
    }
    if (status) return status;
    sub->started = true;
    if (sub->observer && sub->kind != NET_DISCOVER && sub->kind != CLASSIC_DISCOVER) {
        if (pthread_create(&sub->thread, NULL, poll_subscription, sub) != 0) return ALLBLUE_ERR_INTERNAL;
        sub->polling = true;
    }
    return ALLBLUE_OK;
}

void *ab_subscription_create(napi_env env, napi_value operation, napi_value args, napi_value callback) {
    char *name = ab_copy_string(env, operation, 64);
    if (!name) return NULL;
    size_t i = 0;
    for (; i < sizeof(watches) / sizeof(watches[0]); i++) if (!strcmp(watches[i].name, name)) break;
    free(name);
    if (i == sizeof(watches) / sizeof(watches[0])) return NULL;

    Subscription *sub = calloc(1, sizeof(*sub));
    if (!sub) return NULL;
    sub->kind = watches[i].kind;
    Fields fields = { true, env, args, NULL };
    sub->transport = (int32_t)ab_get_number(&fields, "transport", 0, ALLBLUE_TRANSPORT_NET, ALLBLUE_TRANSPORT_ALL);
    sub->capacity = (size_t)ab_get_number(&fields, "queueCapacity", 1, 4096, 128);
    sub->interactive = ab_get_bool(&fields, "interactive", false);
    if (sub->kind == DISCOVER && sub->transport == ALLBLUE_TRANSPORT_CLASSIC &&
        ab_property(env, args, "includeCached")) {
        sub->kind = CLASSIC_DISCOVER;
        sub->include_cached = ab_get_bool(&fields, "includeCached", true);
    }
    if (sub->kind == WATCH || sub->kind == WATCH_STATE || sub->kind == BLE_MTU || sub->kind == HID_WATCH) {
        sub->target = ab_retain_resource(ab_find_resource(env, ab_property(env, args, "handle"),
            sub->kind == HID_WATCH ? RESOURCE_HID : RESOURCE_CHANNEL, false));
        if (!sub->target) fields.ok = false;
    }
    napi_value control = ab_property(env, args, "openControl");
    if (control) {
        sub->control = ab_retain_resource(ab_find_resource(env, control, RESOURCE_OPEN_CONTROL, false));
        if (!sub->control) fields.ok = false;
    }
    if (sub->kind == NET_DISCOVER) {
        napi_value options = ab_property(env, args, "net");
        sub->net = ab_net_discovery_parse(env, options ? options : args, sub->control ? sub->control->raw : NULL);
        if (!sub->net) fields.ok = false;
    }
    if (!fields.ok || pthread_mutex_init(&sub->lock, NULL) != 0) {
        ab_resource_release(sub->target);
        ab_resource_release(sub->control);
        ab_net_discovery_free(sub->net);
        free(sub);
        return NULL;
    }
    if (pthread_mutex_init(&sub->operation, NULL) != 0) {
        pthread_mutex_destroy(&sub->lock);
        ab_resource_release(sub->target);
        ab_resource_release(sub->control);
        ab_net_discovery_free(sub->net);
        free(sub);
        return NULL;
    }

    atomic_init(&sub->refs, 1);
    atomic_init(&sub->stopped, false);
    napi_value label = ab_text(env, "ALLBlue subscription", NAPI_AUTO_LENGTH);
    if (!label || napi_create_threadsafe_function(env, callback, NULL, label, sub->capacity, 1, sub, finalize_sub,
        NULL, call_event, &sub->notify) != napi_ok) {
        ab_subscription_close(sub);
        return NULL;
    }
    atomic_fetch_add_explicit(&sub->refs, 1, memory_order_relaxed);
    if (napi_add_env_cleanup_hook(env, cleanup_sub, sub) != napi_ok) {
        sub->cleaned = true;
        ab_subscription_close(sub);
        return NULL;
    }
    if (napi_unref_threadsafe_function(env, sub->notify) != napi_ok) {
        ab_subscription_close(sub);
        return NULL;
    }
    return sub;
}
