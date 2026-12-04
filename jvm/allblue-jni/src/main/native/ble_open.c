#include "net_args.h"

#define BLE(name) JNIEXPORT JNICALL Java_io_allblue_jni_BleNative_##name

static char *string_at(net_args *args, jobjectArray array, jsize i) {
    JNIEnv *env = args->env;
    if ((*env)->ExceptionCheck(env)) return NULL;
    jbyteArray item = (*env)->GetObjectArrayElement(env, array, i);
    char *result = net_bytes(args, item, 1, NULL);
    (*env)->DeleteLocalRef(env, item);
    return result;
}

static allblue_ble_profile_candidate_t *candidates(net_args *args, jobjectArray values, jintArray kinds, jsize size) {
    JNIEnv *env = args->env;
    allblue_ble_profile_candidate_t *list = net_alloc(args, (size_t)size / 4, sizeof(*list));
    for (jsize i = 0; list && i < size; i += 4) {
        jint kind[4];
        (*env)->GetIntArrayRegion(env, kinds, i, 4, kind);
        if ((*env)->ExceptionCheck(env)) return NULL;
        allblue_ble_profile_candidate_t *c = &list[i / 4];
        allblue_ble_uuid_match_t *fields[] = {&c->service, &c->write, &c->notify, &c->flow};
        for (int j = 0; j < 4; j++) {
            fields[j]->kind = kind[j];
            fields[j]->value = string_at(args, values, i + j);
            if ((*env)->ExceptionCheck(env)) return NULL;
        }
    }
    return list;
}

static jlong open_impl(JNIEnv *env, jclass type, jobjectArray text, jintArray options, jobject parser, jint credits,
                jint mtu, jobjectArray values, jintArray kinds, jlong control, jboolean interactive, jint operation) {
    if (!text || !options || !values || !kinds || (*env)->GetArrayLength(env, text) != 5 ||
        (*env)->GetArrayLength(env, options) != 11) {
        raise_java(env, "java/lang/IllegalArgumentException", "Invalid BLE endpoint");
        return 0;
    }
    jsize size = (*env)->GetArrayLength(env, values);
    if (size % 4 || (*env)->GetArrayLength(env, kinds) != size) {
        raise_java(env, "java/lang/IllegalArgumentException", "Invalid BLE profile candidates");
        return 0;
    }
    jint n[11];
    (*env)->GetIntArrayRegion(env, options, 0, 11, n);
    if ((*env)->ExceptionCheck(env)) return 0;
    if ((size || n[10]) && !core.ble_profile_info) {
        raise_java(env, "java/lang/UnsupportedOperationException", "Native library lacks BLE candidates and pacing");
        return 0;
    }
    channel *ch = allocate(env, sizeof(*ch));
    if (!ch) return 0;
    jlong result = 0;
    net_args args = {env, NULL};
    char *s[5];
    for (jsize i = 0; i < 5; i++) s[i] = string_at(&args, text, i);
    if (!(*env)->ExceptionCheck(env) && parser) ch->parser = subscribe(env, parser);
    allblue_custom_flow_t flow = {sizeof(flow), (uint32_t)credits, (uint32_t)mtu, on_flow, ch->parser};
    if (!(*env)->ExceptionCheck(env)) {
        allblue_ble_open_opts_t opts = {
            .struct_size=sizeof(opts), .device_id=s[0], .service_uuid=s[1], .write_uuid=s[2],
            .notify_uuid=s[3], .flow_uuid=s[4], .profile=n[0], .write_with_response=n[1],
            .write_mode=n[2], .override_chunk_size=(size_t)n[3], .service_selection_order=(size_t)n[4],
            .preferred_mtu=(uint16_t)n[5], .ivt_fallback_on_credit_timeout=(uint8_t)n[6],
            .connect_timeout_ms=(uint32_t)n[7], .ring_capacity=(size_t)n[8], .write_stall_timeout_ms=(uint32_t)n[9],
            .inter_chunk_delay_ms=(uint32_t)n[10], .profile_candidate_count=(size_t)size / 4,
            .profile_candidates=candidates(&args, values, kinds, size), .custom_flow=parser ? &flow : NULL};
        if (!(*env)->ExceptionCheck(env)) result = endpoint_operation(env, 1, &opts, control, interactive, operation, ch);
    }
    net_done(&args);
    if (!ch->handle) { release(env, ch->parser); free(ch); }
    return result;
}

jlong BLE(open)(JNIEnv *env, jclass type, jobjectArray text, jintArray options, jobject parser, jint credits,
                jint mtu, jobjectArray values, jintArray kinds) {
    return open_impl(env, type, text, options, parser, credits, mtu, values, kinds, 0, JNI_FALSE, 0);
}

jlong BLE(openControlled)(JNIEnv *env, jclass type, jobjectArray text, jintArray options, jobject parser, jint credits,
                jint mtu, jobjectArray values, jintArray kinds, jlong control, jboolean interactive) {
    return open_impl(env, type, text, options, parser, credits, mtu, values, kinds, control, interactive, 0);
}

jlong BLE(endpointOperation)(JNIEnv *env, jclass type, jobjectArray text, jintArray options, jobject parser, jint credits,
                jint mtu, jobjectArray values, jintArray kinds, jlong control, jboolean interactive, jint operation) {
    return open_impl(env, type, text, options, parser, credits, mtu, values, kinds, control, interactive, operation);
}
