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

jlong HID(prepareOutput)(JNIEnv *env, jclass type, jlong token) {
    if (!hid.prepare_output_write || !hid.prepared_output_write_report || !hid.prepared_write_free) return 0;
    allblue_hid_prepared_write_t *ticket = NULL;
    check(env, hid.prepare_output_write(HANDLE(allblue_hid_device_t, token), &ticket), 1);
    return TOKEN(ticket);
}
void HID(freeOutput)(JNIEnv *env, jclass type, jlong token) {
    hid.prepared_write_free(HANDLE(allblue_hid_prepared_write_t, token));
}
void HID(cancelWrites)(JNIEnv *env, jclass type, jlong token) {
    if (!hid.cancel_writes) { throw_status(env, ALLBLUE_HID_ERR_UNSUPPORTED, "Native runtime lacks HID cancellation"); return; }
    check(env, hid.cancel_writes(HANDLE(allblue_hid_device_t, token)), 1);
}

jbyteArray HID(outputReport)(JNIEnv *env, jclass type, jlong token, jint id, jbyteArray payload,
                             jobject submitted, jlongArray result) {
    if (!payload || !result || (*env)->GetArrayLength(env, result) != 7 || id < 0 || id > 255) {
        raise_java(env, "java/lang/IllegalArgumentException", "Invalid output report arguments");
        return NULL;
    }
    char *data = copy_array(env, payload, 0);
    if (!data) return NULL;
    subscription *sub = submitted ? subscribe(env, submitted) : NULL;
    jbyteArray diagnostic = NULL;
    if (!submitted || sub) {
        allblue_hid_write_report_t report = {.struct_size = sizeof(report)};
        allblue_hid_status_t status = hid.prepared_output_write_report(HANDLE(allblue_hid_prepared_write_t, token),
                (uint8_t)id, (const uint8_t *)data, (size_t)(*env)->GetArrayLength(env, payload),
                sub ? on_complete : NULL, sub, &report);
        if (check(env, status, 1)) {
            const char *msg = report.status ? hid.last_error_message() : NULL;
            if (msg) diagnostic = bytes(env, msg, strlen(msg));
            jlong fields[] = {report.outcome, report.confirmation, report.status, (jlong)report.confirmed_bytes,
                    report.submitted_unknown_bytes == SIZE_MAX ? -1 : (jlong)report.submitted_unknown_bytes,
                    (jlong)report.unsubmitted_bytes, report.observes_submission};
            if (!(*env)->ExceptionCheck(env)) (*env)->SetLongArrayRegion(env, result, 0, 7, fields);
        }
    }
    release(env, sub);
    free(data);
    return diagnostic;
}
