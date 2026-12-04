#include "net_args.h"

static void set_bytes(JNIEnv *env, jobjectArray array, jsize i, const void *value, size_t count) {
    if (!value || (*env)->ExceptionCheck(env)) return;
    jbyteArray copied = bytes(env, value, count);
    if (copied && !(*env)->ExceptionCheck(env)) (*env)->SetObjectArrayElement(env, array, i, copied);
    (*env)->DeleteLocalRef(env, copied);
}

// Native text is UTF-8. Java decodes the copied byte arrays with StandardCharsets.UTF_8.
static void deliver(JNIEnv *env, jobject listener, const char *const *fields, jsize count,
        const jlong *numbers, jsize n, const allblue_net_detail_t *detail) {
    if ((*env)->ExceptionCheck(env) || (*env)->PushLocalFrame(env, 10) < 0) return;
    jobjectArray texts = (*env)->NewObjectArray(env, count, bytes_class, NULL);
    if (!texts) goto done;
    for (jsize i = 0; i < count; ++i) {
        if (fields[i]) set_bytes(env, texts, i, fields[i], strlen(fields[i]));
    }
    if ((*env)->ExceptionCheck(env)) goto done;
    jlongArray nums = (*env)->NewLongArray(env, n);
    if (!nums) goto done;
    (*env)->SetLongArrayRegion(env, nums, 0, n, numbers);
    if ((*env)->ExceptionCheck(env)) goto done;
    jbyteArray response = NULL;
    jobjectArray keys = NULL, values = NULL;
    if (detail) {
        if (detail->txt_count > INT_MAX) {
            raise_java(env, "java/lang/IllegalArgumentException", "Too many TXT records");
            goto done;
        }
        response = bytes(env, detail->raw_probe_response, detail->raw_probe_length);
        if (!response) goto done;
        keys = (*env)->NewObjectArray(env, (jsize)detail->txt_count, bytes_class, NULL);
        if (!keys) goto done;
        values = (*env)->NewObjectArray(env, (jsize)detail->txt_count, bytes_class, NULL);
        if (!values) goto done;
        for (jsize i = 0; i < (jsize)detail->txt_count; ++i) {
            const allblue_txt_record_t *r = &detail->txt_records[i];
            set_bytes(env, keys, i, r->key, strlen(r->key));
            set_bytes(env, values, i, r->value, r->length);
        }
    }
    if (!(*env)->ExceptionCheck(env))
        (*env)->CallVoidMethod(env, listener, net_receive, texts, nums, response, keys, values);
done:
    (*env)->PopLocalFrame(env, NULL);
}

void net_deliver(JNIEnv *env, jobject listener, const allblue_net_detail_t *d) {
    const char *fields[] = {d->host, d->hostname, d->service_type, d->bind.interface_name, d->bind.local_ip,
        core.net_service_instance_name ? core.net_service_instance_name(d) : NULL};
    jlong nums[] = {d->port, d->protocol, d->bind.interface_index, (jlong)d->bind.network_handle};
    deliver(env, listener, fields, 6, nums, 4, d);
}
static void interface_row(const allblue_net_interface_t *row, void *ctx) {
    net_sync *s = ctx;
    const char *fields[] = {row->bind.interface_name, row->bind.local_ip};
    jlong numbers[] = {row->bind.interface_index, (jlong)row->bind.network_handle, row->prefix_len, row->kind};
    deliver(s->env, s->listener, fields, 2, numbers, 4, NULL);
}

void NET(interfaces)(JNIEnv *env, jclass type, jobject listener) {
    if (!core.net_interfaces) {
        throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "Interface enumeration is unavailable");
        return;
    }
    net_sync ctx = {env, listener};
    int status = core.net_interfaces(interface_row, &ctx);
    if (!(*env)->ExceptionCheck(env)) check(env, status, 0);
}

void net_finished(int32_t status, const char *diagnostic, void *ctx) {
    subscription *sub = ctx;
    callback_thread thread = {0};
    if (!enter_callback_thread(&thread)) return;
    JNIEnv *env = thread.env;
    jbyteArray text = diagnostic ? bytes(env, diagnostic, strlen(diagnostic)) : NULL;
    if (!(*env)->ExceptionCheck(env)) (*env)->CallVoidMethod(env, sub->events, net_complete, status, text);
    (*env)->DeleteLocalRef(env, text);
    leave_callback_thread(&thread);
}
static void radio_numbers(jlong *out, const allblue_wifi_radio_t *radio) {
    out[0] = radio && radio->has_rssi ? radio->rssi_dbm : INT_MIN;
    out[1] = radio ? radio->frequency_mhz : 0;
    out[2] = radio && radio->has_timestamp ? (jlong)radio->seen_timestamp_ms : -1;
    out[3] = radio ? radio->band : 0;
}

void net_info(const allblue_wifi_info_t *info, void *ctx) {
    net_sync *s = ctx;
    const allblue_wifi_radio_t *radio = core.wifi_info_radio ? core.wifi_info_radio(info) : NULL;
    const char *fields[] = {info->ssid, info->gateway_ip, info->bind.interface_name, info->bind.local_ip, radio ? radio->bssid : NULL};
    jlong nums[7] = {info->prefix_len, info->bind.interface_index, (jlong)info->bind.network_handle};
    radio_numbers(nums + 3, radio);
    deliver(s->env, s->listener, fields, 5, nums, 7, NULL);
}
void net_point(const allblue_wifi_access_point_t *point, void *ctx) {
    net_sync *s = ctx;
    const allblue_wifi_radio_t *radio = core.wifi_access_point_radio ? core.wifi_access_point_radio(point) : NULL;
    const char *fields[] = {point->ssid, radio ? radio->bssid : NULL};
    jlong nums[5] = {point->security >= 0 && point->security < NET_WIFI_SECURITY_UNSUPPORTED
        ? point->security : NET_WIFI_SECURITY_UNSUPPORTED};
    radio_numbers(nums + 1, radio);
    deliver(s->env, s->listener, fields, 2, nums, 5, NULL);
}

void NET(channelNetInfo)(JNIEnv *env, jclass type, jlong token, jobject listener) {
    if (!core.channel_net_info) return;
    allblue_net_info_t info = {0};
    channel *ch = HANDLE(channel, token);
    if (!check(env, core.channel_net_info(ch->handle, &info), 0)) return;
    const char *fields[] = {info.local_ip[0] ? info.local_ip : NULL,
                            info.remote_ip[0] ? info.remote_ip : NULL};
    jlong numbers[] = {info.local_port, info.remote_port, info.local_scope_id, info.remote_scope_id};
    deliver(env, listener, fields, 2, numbers, 4, NULL);
}
