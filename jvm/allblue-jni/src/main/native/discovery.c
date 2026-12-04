#include "net_args.h"

static jobjectArray strings(JNIEnv *env, const char *const *items, size_t count) {
    if (count > INT_MAX) {
        raise_java(env, "java/lang/IllegalArgumentException", "Too many native strings");
        return NULL;
    }
    jobjectArray result = (*env)->NewObjectArray(env, (jsize)count, bytes_class, NULL);
    for (size_t i = 0; result && i < count; i++) {
        if (!items[i]) continue;
        jbyteArray value = bytes(env, items[i], strlen(items[i]));
        if (value && !(*env)->ExceptionCheck(env)) (*env)->SetObjectArrayElement(env, result, (jsize)i, value);
        (*env)->DeleteLocalRef(env, value);
        if ((*env)->ExceptionCheck(env)) break;
    }
    return result;
}

static jobject record(JNIEnv *env, const char **names, size_t names_len, jint *numbers, jsize n,
                      const uint8_t *data, size_t len, const char *const *services, size_t service_count) {
    if ((*env)->PushLocalFrame(env, 8) < 0) return NULL;
    jobject result = NULL;
    jobjectArray text = strings(env, names, names_len);
    if ((*env)->ExceptionCheck(env)) goto done;
    jintArray fields = (*env)->NewIntArray(env, n);
    if (!fields) goto done;
    (*env)->SetIntArrayRegion(env, fields, 0, n, numbers);
    if ((*env)->ExceptionCheck(env)) goto done;
    jbyteArray payload = bytes(env, data, len);
    if ((*env)->ExceptionCheck(env)) goto done;
    jobjectArray uuids = strings(env, services, service_count);
    if (!(*env)->ExceptionCheck(env))
        result = (*env)->NewObject(env, record_class, record_ctor, text, fields, payload, uuids);
done:
    return (*env)->PopLocalFrame(env, result);
}

jobject core_record(JNIEnv *env, const allblue_device_t *d) {
    const char *names[] = {d->id, d->name, d->serial_number, d->path};
    jint fields[] = {d->transport, d->rssi, d->connectable, d->paired, d->vid, d->pid,
                     d->interface_number, d->manufacturer_company_id};
    if (d->transport == ALLBLUE_TRANSPORT_USB && d->path && core.device_usb_interfaces) {
        const allblue_usb_interface_t *items = NULL;
        size_t count = 0;
        if (!check(env, core.device_usb_interfaces(d, &items, &count), 0)) return NULL;
        if (count > (INT_MAX - 8) / 6) {
            raise_java(env, "java/lang/IllegalArgumentException", "Too many USB interfaces");
            return NULL;
        }
        if (count) {
            jint *usb = allocate(env, (8 + 6 * count) * sizeof(jint));
            if (!usb) return NULL;
            memcpy(usb, fields, sizeof(fields));
            for (size_t i = 0; i < count; ++i) {
                const allblue_usb_interface_t f = items[i];
                const jint descriptor[] = {f.number, f.alternate_setting, f.class_code,
                                           f.subclass_code, f.protocol_code, f.endpoint_count};
                memcpy(usb + 8 + 6 * i, descriptor, sizeof(descriptor));
            }
            jobject row = record(env, names, 4, usb, (jsize)(8 + 6 * count), NULL, 0, NULL, 0);
            free(usb);
            return row;
        }
    }
    jobject result = record(env, names, 4, fields, 8, d->manufacturer_data, d->manufacturer_data_len,
                  d->service_uuids, d->service_uuids_len);
    if (result && d->transport == ALLBLUE_TRANSPORT_BLE)
        copy_advertisement(env, d, result);
    return (*env)->ExceptionCheck(env) ? NULL : result;
}

jobject hid_record(JNIEnv *env, const allblue_hid_info_t *d) {
    const char *names[] = {d->id, d->path, d->serial_number, d->manufacturer, d->product};
    jint fields[] = {d->vid, d->pid, d->release_number, d->usage_page, d->usage, d->bus_type,
                     (jint)d->max_input_report_len, (jint)d->max_output_report_len, (jint)d->max_feature_report_len};
    return record(env, names, 5, fields, 9, NULL, 0, NULL, 0);
}

static jobjectArray snapshot(JNIEnv *env, int is_hid, int transport) {
    size_t count = 0;
    allblue_device_t *devices = NULL;
    allblue_hid_info_t *infos = NULL;
    int status = is_hid ? hid.devices(NULL, NULL, &infos, &count)
                        : core.devices(transport, NULL, NULL, &devices, &count);
    if (!check(env, status, is_hid)) return NULL;
    jobjectArray array = NULL;
    if (count <= INT_MAX) array = (*env)->NewObjectArray(env, (jsize)count, record_class, NULL);
    else raise_java(env, "java/lang/IllegalArgumentException", "Too many devices");
    for (size_t i = 0; array && i < count; i++) {
        jobject item = is_hid ? hid_record(env, &infos[i]) : core_record(env, &devices[i]);
        if (item && !(*env)->ExceptionCheck(env)) (*env)->SetObjectArrayElement(env, array, (jsize)i, item);
        (*env)->DeleteLocalRef(env, item);
        if ((*env)->ExceptionCheck(env)) break;
    }
    if (is_hid) hid.devices_free(infos, count);
    else core.devices_free(devices, count);
    return array;
}

jobjectArray CORE(devices)(JNIEnv *env, jclass type, jint transport) { return snapshot(env, 0, transport); }
jobjectArray HID(devices)(JNIEnv *env, jclass type) { return snapshot(env, 1, 0); }

jlong CORE(discover)(JNIEnv *env, jclass type, jint transport, jobject events) {
    subscription *sub = subscribe(env, events);
    if (!sub) return 0;
    allblue_discoverer_t *d = NULL;
    if (!check(env, core.discover(transport, NULL, on_device, sub, &d), 0)) { release(env, sub); return 0; }
    sub->discoverer = d;
    return TOKEN(sub);
}
jlong CORE(discoverClassic)(JNIEnv *env, jclass type, jboolean cached, jobject events) {
    REQUIRE_NET(env, discover_classic, 0);
    subscription *sub = subscribe(env, events);
    if (!sub) return 0;
    allblue_discoverer_t *d = NULL;
    if (!check(env, core.discover_classic(cached, on_complete, NULL, on_device, sub, &d), 0)) {
        release(env, sub);
        return 0;
    }
    sub->discoverer = d;
    return TOKEN(sub);
}

void CORE(stop)(JNIEnv *env, jclass type, jlong token) {
    subscription *sub = HANDLE(subscription, token);
    core.discover_stop(sub->discoverer);
    release(env, sub);
}

jlong HID(discover)(JNIEnv *env, jclass type, jobject events) {
    subscription *sub = subscribe(env, events);
    if (!sub) return 0;
    allblue_hid_discoverer_t *d = NULL;
    if (!check(env, hid.discover(NULL, on_hid_device, sub, &d), 1)) { release(env, sub); return 0; }
    sub->discoverer = d;
    return TOKEN(sub);
}
void HID(stop)(JNIEnv *env, jclass type, jlong token) {
    subscription *sub = HANDLE(subscription, token);
    hid.discover_stop(sub->discoverer);
    release(env, sub);
}

jlong CORE(openDiscovery)(JNIEnv *env, jclass type, jint transport) {
    allblue_discover_watcher_t *watcher = NULL;
    if (!check(env, core.discover_watcher_open(transport, 256, NULL, NULL, &watcher), 0)) return 0;
    return TOKEN(watcher);
}

jlong CORE(openInteractiveDiscovery)(JNIEnv *env, jclass type, jint transport, jlong control) {
    if (!core.discover_watcher_open_with_access) {
        throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "Native interactive discovery is unavailable");
        return 0;
    }
    allblue_discover_watcher_t *watcher = NULL;
    if (!check(env, core.discover_watcher_open_with_access(transport, 256, 1,
            HANDLE(allblue_open_control_t, control), NULL, NULL, &watcher), 0)) return 0;
    return TOKEN(watcher);
}

jobject CORE(nextDevice)(JNIEnv *env, jclass type, jlong token) {
    allblue_device_t *device = NULL;
    if (!check(env, core.discover_watcher_try_next(HANDLE(allblue_discover_watcher_t, token), &device), 0)
            || !device) return NULL;
    jobject result = core_record(env, device);
    core.devices_free(device, 1);
    return result;
}

void CORE(closeDiscovery)(JNIEnv *env, jclass type, jlong token) {
    core.discover_watcher_close(HANDLE(allblue_discover_watcher_t, token));
}
