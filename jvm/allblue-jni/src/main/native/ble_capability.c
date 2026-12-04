#include "net_args.h"

#define BLE(name) JNIEXPORT JNICALL Java_io_allblue_jni_BleNative_##name

static jintArray limits(JNIEnv *env, const allblue_ble_mtu_t *m) {
    jint values[] = {(jint)m->att_mtu, (jint)m->max_write_payload, (jint)m->peer_limit, (jint)m->effective_payload};
    jintArray result = (*env)->NewIntArray(env, 4);
    if (result) (*env)->SetIntArrayRegion(env, result, 0, 4, values);
    return result;
}

jbyteArray BLE(readCharacteristic)(JNIEnv *env, jclass type, jlong token, jbyteArray service,
                                   jbyteArray characteristic, jlong timeout) {
    REQUIRE_NET(env, ble_read_characteristic, NULL);
    net_args args = {env, NULL};
    char *s = net_bytes(&args, service, 1, NULL);
    char *c = net_bytes(&args, characteristic, 1, NULL);
    uint8_t value[512]; // Maximum ATT attribute value, so a long result never triggers a second read.
    size_t n = 0;
    jbyteArray result = NULL;
    if (!(*env)->ExceptionCheck(env) && check(env, core.ble_read_characteristic(HANDLE(channel, token)->handle,
            s, c, value, sizeof(value), (uint32_t)timeout, &n), 0)) {
        if (n <= sizeof(value)) result = bytes(env, value, n);
        else raise_java(env, "java/lang/IllegalStateException", "Invalid GATT result length");
    }
    net_done(&args);
    return result;
}

jintArray BLE(mtu)(JNIEnv *env, jclass type, jlong token) {
    REQUIRE_NET(env, ble_mtu, NULL);
    allblue_ble_mtu_t m;
    return check(env, core.ble_mtu(HANDLE(channel, token)->handle, &m), 0) ? limits(env, &m) : NULL;
}

jobjectArray BLE(profile)(JNIEnv *env, jclass type, jlong token, jintArray options) {
    REQUIRE_NET(env, ble_profile_info, NULL);
    if (!options || (*env)->GetArrayLength(env, options) != 2) {
        raise_java(env, "java/lang/IllegalArgumentException", "Invalid profile output");
        return NULL;
    }
    allblue_ble_profile_info_t info;
    if (!check(env, core.ble_profile_info(HANDLE(channel, token)->handle, &info), 0)) return NULL;
    jint mode[] = {info.write_with_response, info.write_mode};
    (*env)->SetIntArrayRegion(env, options, 0, 2, mode);
    if ((*env)->ExceptionCheck(env)) return NULL;
    jclass string = (*env)->FindClass(env, "java/lang/String");
    if (!string) return NULL;
    jobjectArray result = (*env)->NewObjectArray(env, 4, string, NULL);
    const char *names[] = {info.service_uuid, info.write_uuid, info.notify_uuid, info.flow_uuid};
    for (int i = 0; result && i < 4; i++) {
        if (!names[i][0]) continue;
        jstring value = (*env)->NewStringUTF(env, names[i]); // Canonical ASCII UUID.
        if (!value) return NULL;
        (*env)->SetObjectArrayElement(env, result, i, value);
        (*env)->DeleteLocalRef(env, value);
        if ((*env)->ExceptionCheck(env)) return NULL;
    }
    return result;
}

jint BLE(adapterState)(JNIEnv *env, jclass type) {
    REQUIRE_NET(env, ble_adapter_state, 0);
    int32_t value = 0;
    check(env, core.ble_adapter_state(&value), 0);
    return value;
}

jlong BLE(watchAdapter)(JNIEnv *env, jclass type) {
    REQUIRE_NET(env, ble_watch_adapter_state, 0);
    REQUIRE_NET(env, ble_adapter_state_next, 0);
    REQUIRE_NET(env, ble_observer_cancel, 0);
    REQUIRE_NET(env, ble_observer_free, 0);
    allblue_ble_observer_t *w = NULL;
    check(env, core.ble_watch_adapter_state(&w), 0);
    return TOKEN(w);
}

jlong BLE(watchMtu)(JNIEnv *env, jclass type, jlong token) {
    REQUIRE_NET(env, ble_watch_mtu, 0);
    REQUIRE_NET(env, ble_mtu_next, 0);
    REQUIRE_NET(env, ble_observer_cancel, 0);
    REQUIRE_NET(env, ble_observer_free, 0);
    allblue_ble_observer_t *w = NULL;
    check(env, core.ble_watch_mtu(HANDLE(channel, token)->handle, &w), 0);
    return TOKEN(w);
}

jint BLE(nextAdapter)(JNIEnv *env, jclass type, jlong observer) {
    int32_t value = 0;
    check(env, core.ble_adapter_state_next(HANDLE(allblue_ble_observer_t, observer), 60000, &value), 0);
    return value;
}

jintArray BLE(nextMtu)(JNIEnv *env, jclass type, jlong observer) {
    allblue_ble_mtu_t m;
    return check(env, core.ble_mtu_next(HANDLE(allblue_ble_observer_t, observer), 60000, &m), 0) ? limits(env, &m) : NULL;
}

void BLE(cancel)(JNIEnv *env, jclass type, jlong observer) { core.ble_observer_cancel(HANDLE(allblue_ble_observer_t, observer)); }
void BLE(free)(JNIEnv *env, jclass type, jlong observer) { core.ble_observer_free(HANDLE(allblue_ble_observer_t, observer)); }
