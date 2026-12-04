#include "bridge.h"

jboolean CORE(isDiscovering)(JNIEnv *env, jclass type, jint transport) {
    if (!core.is_discovering) {
        throw_status(env, -7, "Native discovery activity is unavailable");
        return JNI_FALSE;
    }
    uint8_t active = 0;
    return check(env, core.is_discovering(transport, &active), 0) && active;
}

jlong CORE(watchDiscoveryState)(JNIEnv *env, jclass type, jint transport) {
    if (!core.watch_discovery_state || !core.discovery_state_next ||
        !core.discovery_state_stop || !core.discovery_state_free) {
        throw_status(env, -7, "Native discovery activity watcher is unavailable");
        return 0;
    }
    allblue_discovery_state_watcher_t *watch = NULL;
    if (!check(env, core.watch_discovery_state(transport, &watch), 0)) return 0;
    return TOKEN(watch);
}

jint CORE(nextDiscoveryState)(JNIEnv *env, jclass type, jlong token) {
    int32_t state = -1;
    check(env, core.discovery_state_next(HANDLE(allblue_discovery_state_watcher_t, token), 0, &state), 0);
    return state;
}

void CORE(closeDiscoveryState)(JNIEnv *env, jclass type, jlong token) {
    allblue_discovery_state_watcher_t *watch = HANDLE(allblue_discovery_state_watcher_t, token);
    core.discovery_state_stop(watch);
    core.discovery_state_free(watch);
}

jboolean HID(isDiscovering)(JNIEnv *env, jclass type) {
    if (!hid.is_discovering) {
        throw_status(env, -7, "Native discovery activity is unavailable");
        return JNI_FALSE;
    }
    uint8_t active = 0;
    return check(env, hid.is_discovering(&active), 1) && active;
}

jlong HID(watchDiscoveryState)(JNIEnv *env, jclass type) {
    if (!hid.watch_discovery_state || !hid.discovery_state_next ||
        !hid.discovery_state_stop || !hid.discovery_state_free) {
        throw_status(env, -7, "Native discovery activity watcher is unavailable");
        return 0;
    }
    allblue_hid_discovery_state_watcher_t *watch = NULL;
    if (!check(env, hid.watch_discovery_state(&watch), 1)) return 0;
    return TOKEN(watch);
}

jint HID(nextDiscoveryState)(JNIEnv *env, jclass type, jlong token) {
    int32_t state = -1;
    check(env, hid.discovery_state_next(HANDLE(allblue_hid_discovery_state_watcher_t, token), 1, &state), 1);
    return state;
}

void HID(stopDiscoveryState)(JNIEnv *env, jclass type, jlong token) {
    allblue_hid_discovery_state_watcher_t *watch = HANDLE(allblue_hid_discovery_state_watcher_t, token);
    hid.discovery_state_stop(watch);
}

void HID(freeDiscoveryState)(JNIEnv *env, jclass type, jlong token) {
    hid.discovery_state_free(HANDLE(allblue_hid_discovery_state_watcher_t, token));
}

void HID(discoveryStatus)(JNIEnv *env, jclass type, jlong token) {
    subscription *sub = HANDLE(subscription, token);
    if (hid.discover_status) check(env, hid.discover_status(sub->discoverer), 1);
}
