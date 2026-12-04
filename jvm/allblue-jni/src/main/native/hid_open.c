#define _POSIX_C_SOURCE 200809L
#include "bridge.h"

#if defined(__linux__)
#include <fcntl.h>
#include <unistd.h>
#endif

jlong HID(openControl)(JNIEnv *env, jclass type, jlong attempts, jlong delay, jlong timeout) {
    if (!hid.open_control_new || !hid.open_control_cancel || !hid.open_control_free) {
        throw_status(env, ALLBLUE_HID_ERR_UNSUPPORTED, "Native HID open control is unavailable");
        return 0;
    }
    if (attempts < 0 || attempts > UINT32_MAX || delay < 0 || delay > UINT32_MAX ||
            timeout < 0 || timeout > UINT32_MAX || (attempts && !timeout)) {
        throw_status(env, ALLBLUE_HID_ERR_INVALID_ARG, "Invalid HID open retry policy");
        return 0;
    }
    allblue_hid_open_retry_t retry = {sizeof(retry), (uint32_t)attempts, (uint32_t)delay, (uint32_t)timeout};
    allblue_hid_open_control_t *control = NULL;
    if (!check(env, hid.open_control_new(attempts ? &retry : NULL, &control), 1)) return 0;
    return TOKEN(control);
}

void HID(cancelOpen)(JNIEnv *env, jclass type, jlong token) {
    hid.open_control_cancel(HANDLE(allblue_hid_open_control_t, token));
}

void HID(freeOpen)(JNIEnv *env, jclass type, jlong token) {
    hid.open_control_free(HANDLE(allblue_hid_open_control_t, token));
}

jlong HID(openControlled)(JNIEnv *env, jclass type, jbyteArray path, jlong token) {
    if (!hid.open_with_control) {
        throw_status(env, ALLBLUE_HID_ERR_UNSUPPORTED, "Native controlled HID open is unavailable");
        return 0;
    }
    char *key = copy_array(env, path, 1);
    if (!key) return 0;
    allblue_hid_device_t *device = NULL;
    int status = hid.open_with_control(key, HANDLE(allblue_hid_open_control_t, token), &device);
    free(key);
    return check(env, status, 1) ? TOKEN(device) : 0;
}

jlong HID(openAndroidFd)(JNIEnv *env, jclass type, jint descriptor, jint iface, jlong token) {
    if (descriptor < 0 || iface < 0 || iface > UINT8_MAX) {
        throw_status(env, ALLBLUE_HID_ERR_INVALID_ARG, "Invalid HID descriptor or interface");
        return 0;
    }
    if ((token && !hid.open_android_fd_with_control) || (!token && !hid.open_android_fd)) {
        throw_status(env, ALLBLUE_HID_ERR_UNSUPPORTED, "Native Android HID descriptor open is unavailable");
        return 0;
    }
    allblue_hid_device_t *device = NULL;
    int status = token ? hid.open_android_fd_with_control(descriptor, (uint8_t)iface,
        HANDLE(allblue_hid_open_control_t, token), &device) : hid.open_android_fd(descriptor, (uint8_t)iface, &device);
    return check(env, status, 1) ? TOKEN(device) : 0;
}

jint HID(duplicateOpenFd)(JNIEnv *env, jclass type, jint descriptor) {
#if defined(__linux__)
    int owned = fcntl(descriptor, F_DUPFD_CLOEXEC, 0);
    if (owned >= 0) return owned;
    throw_status(env, ALLBLUE_HID_ERR_INVALID_ARG, "Cannot duplicate HID descriptor");
#else
    (void)descriptor;
    throw_status(env, ALLBLUE_HID_ERR_UNSUPPORTED, "Android HID descriptor open is unavailable");
#endif
    return -1;
}

void HID(releaseOpenFd)(JNIEnv *env, jclass type, jint descriptor) {
#if defined(__linux__)
    if (descriptor >= 0) close(descriptor);
#else
    (void)descriptor;
#endif
}
