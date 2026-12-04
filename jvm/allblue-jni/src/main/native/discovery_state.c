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
