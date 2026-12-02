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
    const char *fields[] = {d->host, d->hostname, d->service_type, d->bind.interface_name, d->bind.local_ip};
    jlong nums[] = {d->port, d->protocol, d->bind.interface_index, (jlong)d->bind.network_handle};
    deliver(env, listener, fields, 5, nums, 4, d);
}
void net_info(const allblue_wifi_info_t *info, void *ctx) {
    net_sync *s = ctx;
    const char *fields[] = {info->ssid, info->gateway_ip, info->bind.interface_name, info->bind.local_ip};
    jlong nums[] = {info->prefix_len, info->bind.interface_index, (jlong)info->bind.network_handle};
    deliver(s->env, s->listener, fields, 4, nums, 3, NULL);
}
void net_point(const allblue_wifi_access_point_t *point, void *ctx) {
    net_sync *s = ctx;
    const char *fields[] = {point->ssid};
    jlong nums[] = {point->security};
    deliver(s->env, s->listener, fields, 1, nums, 1, NULL);
}
