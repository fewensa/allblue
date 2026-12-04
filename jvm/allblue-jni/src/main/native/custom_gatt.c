#include "custom_driver.h"

/* Callback arguments live only for this invocation. The JVM driver sees copied arrays. */
static allblue_status_t read_value(void *ctx, const char *service, const char *id, uint32_t timeout,
                                   uint8_t *dest, size_t cap, size_t *written) {
    callback_thread t = {0};
    if (!enter_callback_thread(&t)) return ALLBLUE_ERR_INTERNAL;
    JNIEnv *env = t.env;
    driver *d = ctx;
    int status = ALLBLUE_ERR_INTERNAL;
    if (cap <= INT_MAX && (*env)->PushLocalFrame(env, 3) == 0) {
        jstring characteristic = (*env)->NewStringUTF(env, id);
        jstring scope = characteristic && service ? (*env)->NewStringUTF(env, service) : NULL;
        jbyteArray result = (*env)->ExceptionCheck(env) ? NULL : (*env)->NewByteArray(env, (jsize)cap);
        if (result) {
            jint n = (*env)->CallIntMethod(env, d->adapter, d->read_gatt, characteristic, scope, (jlong)timeout, result);
            if ((*env)->ExceptionCheck(env)) status = ALLBLUE_ERR_IO;
            else if (n < 0) status = n;
            else if ((size_t)n > cap) status = ALLBLUE_ERR_PACKET_TOO_BIG;
            else {
                (*env)->GetByteArrayRegion(env, result, 0, n, (jbyte *)dest);
                *written = (size_t)n;
                status = ALLBLUE_OK;
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
    leave_callback_thread(&t);
    return status;
}

static int copy_uuid(JNIEnv *env, jobjectArray ids, int index, char dest[37]) {
    jstring value = (*env)->GetObjectArrayElement(env, ids, index);
    if ((*env)->ExceptionCheck(env)) return ALLBLUE_ERR_INTERNAL;
    dest[0] = 0;
    if (!value) return ALLBLUE_OK;
    if ((*env)->GetStringLength(env, value) > 36) return ALLBLUE_ERR_INVALID_ARG;
    jsize n = (*env)->GetStringUTFLength(env, value);
    if (n > 36) return ALLBLUE_ERR_INVALID_ARG;
    (*env)->GetStringUTFRegion(env, value, 0, (*env)->GetStringLength(env, value), dest);
    dest[n] = 0;
    return (*env)->ExceptionCheck(env) ? ALLBLUE_ERR_INVALID_ARG : ALLBLUE_OK;
}

static allblue_status_t profile(void *ctx, allblue_ble_profile_info_t *info) {
    callback_thread t = {0};
    if (!enter_callback_thread(&t)) return ALLBLUE_ERR_INTERNAL;
    JNIEnv *env = t.env;
    driver *d = ctx;
    int status = ALLBLUE_ERR_INTERNAL;
    if ((*env)->PushLocalFrame(env, 7) == 0) {
        jclass string = (*env)->FindClass(env, "java/lang/String");
        jobjectArray ids = string ? (*env)->NewObjectArray(env, 4, string, NULL) : NULL;
        jintArray options = ids ? (*env)->NewIntArray(env, 2) : NULL;
        if (options) {
            status = (*env)->CallIntMethod(env, d->adapter, d->profile, ids, options);
            if ((*env)->ExceptionCheck(env)) status = ALLBLUE_ERR_IO;
            if (status == ALLBLUE_OK) {
                jint values[2];
                (*env)->GetIntArrayRegion(env, options, 0, 2, values);
                info->write_with_response = values[0];
                info->write_mode = values[1];
                char *fields[] = {info->service_uuid, info->write_uuid, info->notify_uuid, info->flow_uuid};
                for (int i = 0; i < 4 && status == ALLBLUE_OK; ++i) status = copy_uuid(env, ids, i, fields[i]);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
    leave_callback_thread(&t);
    return status;
}

static allblue_status_t limits(void *ctx, uint32_t peer, allblue_ble_mtu_t *mtu) {
    callback_thread t = {0};
    if (!enter_callback_thread(&t)) return ALLBLUE_ERR_INTERNAL;
    JNIEnv *env = t.env;
    driver *d = ctx;
    int status = ALLBLUE_ERR_INTERNAL;
    jintArray result = (*env)->NewIntArray(env, 4);
    if (result) {
        status = (*env)->CallIntMethod(env, d->adapter, d->limits, (jint)peer, result);
        if ((*env)->ExceptionCheck(env)) status = ALLBLUE_ERR_IO;
        if (status == ALLBLUE_OK) {
            jint v[4];
            (*env)->GetIntArrayRegion(env, result, 0, 4, v);
            *mtu = (allblue_ble_mtu_t){(uint32_t)v[0], (uint32_t)v[1], (uint32_t)v[2], (uint32_t)v[3]};
        }
        (*env)->DeleteLocalRef(env, result);
    }
    leave_callback_thread(&t);
    return status;
}

allblue_custom_gatt_t custom_gatt_callbacks(jboolean observes_mtu) {
    return (allblue_custom_gatt_t){.struct_size = sizeof(allblue_custom_gatt_t), .observes_mtu = observes_mtu,
        .profile_info = profile, .read_value = read_value, .mtu = limits};
}
