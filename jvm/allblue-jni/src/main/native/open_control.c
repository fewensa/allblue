#include "bridge.h"

jlong CORE(openControl)(JNIEnv *env, jclass type, jlong attempts, jlong delay, jlong timeout) {
    if (!core.open_with_options || !core.open_control_new || !core.open_control_remaining || !core.open_control_cancel || !core.open_control_free) {
        throw_status(env, -7, "Native option-bearing open is unavailable");
        return 0;
    }
    if (attempts < 0 || attempts > UINT32_MAX || delay < 0 || delay > UINT32_MAX ||
        timeout < 0 || timeout > UINT32_MAX || (attempts > 0 && timeout == 0)) {
        throw_status(env, -1, "Invalid native open retry options");
        return 0;
    }
    allblue_open_retry_t retry = {sizeof(retry), (uint32_t)attempts, (uint32_t)delay, (uint32_t)timeout};
    allblue_open_control_t *control = NULL;
    if (!check(env, core.open_control_new(attempts == 0 ? NULL : &retry, &control), 0)) return 0;
    return TOKEN(control);
}

jlong CORE(openRemaining)(JNIEnv *env, jclass type, jlong token) {
    uint32_t remaining = 0;
    check(env, core.open_control_remaining(HANDLE(allblue_open_control_t, token), &remaining), 0);
    return remaining;
}

void CORE(cancelOpen)(JNIEnv *env, jclass type, jlong token) {
    core.open_control_cancel(HANDLE(allblue_open_control_t, token));
}

void CORE(freeOpen)(JNIEnv *env, jclass type, jlong token) {
    core.open_control_free(HANDLE(allblue_open_control_t, token));
}

allblue_status_t open_endpoint(JNIEnv *env, int32_t kind, const void *options, jlong token,
        jboolean interactive, allblue_channel_t **out) {
    if (core.open_with_options) {
        allblue_endpoint_t target = {sizeof(target), kind, options};
        allblue_open_options_t scope = {sizeof(scope), interactive != 0, HANDLE(allblue_open_control_t, token)};
        return core.open_with_options(&target, &scope, out);
    }
    if (token || interactive) return -7;
    // Keep existing callers working with an older ABI-v1 library.
    switch (kind) {
        case 1: return core.open_ble(options, out);
        case 2: return core.open_classic(options, out);
        case 3: return core.open_usb(options, out);
        case 4: return core.open_serial(options, out);
        case 5: return core.open_tcp(options, out);
        case 6: return core.open_udp(options, out);
        default: return -1;
    }
}
