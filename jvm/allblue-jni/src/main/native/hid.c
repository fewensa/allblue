#include "bridge.h"

jlong HID(open)(JNIEnv *env, jclass type, jbyteArray path) {
    char *name = copy_array(env, path, 1);
    if (!name) return 0;
    allblue_hid_device_t *dev = NULL;
    check(env, hid.open(name, &dev), 1);
    free(name);
    return TOKEN(dev);
}

jint HID(write)(JNIEnv *env, jclass type, jlong token, jint id, jbyteArray array, jboolean feature) {
    uint8_t *data = (uint8_t *)copy_array(env, array, 0);
    if (!data) return 0;
    size_t length = (size_t)(*env)->GetArrayLength(env, array);
    size_t sent = length;
    allblue_hid_device_t *dev = HANDLE(allblue_hid_device_t, token);
    int status = feature ? hid.send_feature_report(dev, (uint8_t)id, data, length)
                         : hid.write_output_report(dev, (uint8_t)id, data, length, &sent);
    check(env, status, 1);
    free(data);
    return (jint)sent;
}

void HID(clearReadBuffer)(JNIEnv *env, jclass type, jlong token) {
    check(env, hid.clear_read_buffer(HANDLE(allblue_hid_device_t, token)), 1);
}

jbyteArray HID(read)(JNIEnv *env, jclass type, jlong token, jint capacity, jlong timeout, jint feature_id) {
    if (capacity < 0 || capacity == INT_MAX) {
        raise_java(env, "java/lang/IllegalArgumentException", "Invalid report capacity");
        return NULL;
    }
    // Reserve byte zero for the ID only when returning an input report to Java.
    uint8_t *buf = allocate(env, (size_t)capacity + 1);
    if (!buf) return NULL;
    allblue_hid_device_t *dev = HANDLE(allblue_hid_device_t, token);
    size_t n = 0;
    int status = feature_id < 0 ? hid.read_input_report(dev, buf, buf + 1, capacity, timeout, &n)
                                : hid.get_feature_report(dev, (uint8_t)feature_id, buf, capacity, &n);
    jbyteArray result = NULL;
    if (check(env, status, 1)) result = bytes(env, buf, n + (feature_id < 0));
    free(buf);
    return result;
}

jlong HID(watch)(JNIEnv *env, jclass type, jlong token, jobject events) {
    subscription *sub = subscribe(env, events);
    if (!sub) return 0;
    if (!check(env, hid.watch_input_reports(HANDLE(allblue_hid_device_t, token), on_report, sub, &sub->id), 1)) {
        release(env, sub);
        return 0;
    }
    return TOKEN(sub);
}
void HID(unwatch)(JNIEnv *env, jclass type, jlong token, jlong watch) {
    subscription *sub = HANDLE(subscription, watch);
    if (check(env, hid.unwatch(HANDLE(allblue_hid_device_t, token), sub->id), 1)) release(env, sub);
}
void HID(close)(JNIEnv *env, jclass type, jlong token) {
    check(env, hid.close(HANDLE(allblue_hid_device_t, token)), 1);
}
void HID(free)(JNIEnv *env, jclass type, jlong token) { hid.free(HANDLE(allblue_hid_device_t, token)); }
