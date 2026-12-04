#include "bridge.h"

jlong CORE(usbWatchHotplug)(JNIEnv *env, jclass type) {
    allblue_usb_hotplug_t *handle = NULL;
    if (!core.usb_watch_hotplug || !core.usb_hotplug_next || !core.usb_hotplug_close) {
        throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "Android USB hotplug unavailable");
        return 0;
    }
    return check(env, core.usb_watch_hotplug(&handle), 0) ? TOKEN(handle) : 0;
}

jobject CORE(usbHotplugNext)(JNIEnv *env, jclass type, jlong token, jint timeout, jintArray kind) {
    if (!token || timeout < 0 || !kind || (*env)->GetArrayLength(env, kind) != 1) {
        throw_status(env, ALLBLUE_ERR_INVALID_ARG, "Invalid USB hotplug read");
        return NULL;
    }
    allblue_device_t *device = NULL;
    int32_t event = 0;
    if (!check(env, core.usb_hotplug_next(HANDLE(allblue_usb_hotplug_t, token),
            (uint32_t)timeout, &event, &device), 0) || !device) return NULL;
    jobject result = core_record(env, device);
    core.devices_free(device, 1);
    if (!(*env)->ExceptionCheck(env)) {
        const jint value = event;
        (*env)->SetIntArrayRegion(env, kind, 0, 1, &value);
    }
    return result;
}

void CORE(usbHotplugClose)(JNIEnv *env, jclass type, jlong token) {
    if (token) core.usb_hotplug_close(HANDLE(allblue_usb_hotplug_t, token));
}
