#include "bridge.h"

void CORE(showAccessoryPicker)(JNIEnv *env, jclass type, jlong ms) {
    if (ms <= 0 || ms > UINT32_MAX) {
        throw_status(env, ALLBLUE_ERR_INVALID_ARG, "Invalid picker timeout");
        return;
    }
    if (!core.classic_show_accessory_picker) {
        throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "Native library lacks the accessory picker");
        return;
    }
    check(env, core.classic_show_accessory_picker((uint32_t)ms), 0);
}

jlong CORE(watchAccessories)(JNIEnv *env, jclass type) {
    if (!core.classic_watch_accessories || !core.classic_accessory_next ||
            !core.classic_accessory_stop || !core.classic_accessory_free) {
        throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "Native library lacks accessory observation");
        return 0;
    }
    allblue_accessory_watcher *watch = NULL;
    return check(env, core.classic_watch_accessories(&watch), 0) ? TOKEN(watch) : 0;
}

jobject CORE(accessoryNext)(JNIEnv *env, jclass type, jlong token, jboolean wait, jbooleanArray attached) {
    if (!token || !attached || (*env)->GetArrayLength(env, attached) != 1) {
        throw_status(env, ALLBLUE_ERR_INVALID_ARG, "Invalid accessory watcher");
        return NULL;
    }
    uint8_t flag = 0;
    allblue_device_t *device = NULL;
    if (!check(env, core.classic_accessory_next(HANDLE(allblue_accessory_watcher, token), wait,
            &flag, &device), 0) || !device) return NULL;
    jobject result = core_record(env, device);
    core.devices_free(device, 1);
    jboolean value = flag != 0;
    if (!(*env)->ExceptionCheck(env)) (*env)->SetBooleanArrayRegion(env, attached, 0, 1, &value);
    return result;
}

void CORE(accessoryStop)(JNIEnv *env, jclass type, jlong token) {
    if (token) core.classic_accessory_stop(HANDLE(allblue_accessory_watcher, token));
}

void CORE(accessoryFree)(JNIEnv *env, jclass type, jlong token) {
    if (token) core.classic_accessory_free(HANDLE(allblue_accessory_watcher, token));
}
