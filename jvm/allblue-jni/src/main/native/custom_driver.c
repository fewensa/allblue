#include "custom_driver.h"

#define CUSTOM(name) JNIEXPORT JNICALL Java_io_allblue_jni_CustomNative_##name

static allblue_status_t attach(void *ctx, allblue_custom_sink_t *sink) {
    driver *d = ctx;
    callback_thread thread = {0};
    if (!enter_callback_thread(&thread)) return ALLBLUE_ERR_INTERNAL;
    JNIEnv *env = thread.env;
    jint status = (*env)->CallIntMethod(env, d->adapter, d->attach, TOKEN(sink));
    if ((*env)->ExceptionCheck(env)) status = ALLBLUE_ERR_IO;
    leave_callback_thread(&thread);
    return status;
}

static void detach(void *ctx, allblue_custom_sink_t *sink) {
    driver *d = ctx;
    callback_thread thread = {0};
    if (enter_callback_thread(&thread)) {
        JNIEnv *env = thread.env;
        (*env)->CallVoidMethod(env, d->adapter, d->detach, TOKEN(sink));
        leave_callback_thread(&thread);
    }
}

static size_t packet_size(void *ctx) {
    driver *d = ctx;
    callback_thread thread = {0};
    if (!enter_callback_thread(&thread)) return 0;
    JNIEnv *env = thread.env;
    jint size = (*env)->CallIntMethod(env, d->adapter, d->size);
    if ((*env)->ExceptionCheck(env)) size = 0;
    leave_callback_thread(&thread);
    return size > 0 ? (size_t)size : 0;
}

static uint8_t ready(void *ctx) {
    driver *d = ctx;
    callback_thread thread = {0};
    if (!enter_callback_thread(&thread)) return 0;
    JNIEnv *env = thread.env;
    jboolean value = (*env)->CallBooleanMethod(env, d->adapter, d->ready);
    if ((*env)->ExceptionCheck(env)) value = JNI_FALSE;
    leave_callback_thread(&thread);
    return value;
}

static allblue_status_t write_packet(void *ctx, const uint8_t *data, size_t len,
        const allblue_custom_write_t *request, size_t *written, uint8_t *unknown) {
    driver *d = ctx;
    callback_thread thread = {0};
    if (!enter_callback_thread(&thread)) return ALLBLUE_ERR_INTERNAL;
    JNIEnv *env = thread.env;
    int status = ALLBLUE_ERR_INTERNAL;
    jbyteArray packet = bytes(env, data, len);
    jintArray progress = packet ? (*env)->NewIntArray(env, 2) : NULL;
    if (progress) {
        status = (*env)->CallIntMethod(env, d->adapter, d->write, packet, TOKEN(request), progress);
        if ((*env)->ExceptionCheck(env)) {
            (*env)->ExceptionClear(env);
            status = ALLBLUE_ERR_IO;
        }
        jint fields[2] = {0};
        (*env)->GetIntArrayRegion(env, progress, 0, 2, fields);
        *written = (size_t)fields[0];
        *unknown = fields[1] != 0;
    }
    (*env)->DeleteLocalRef(env, progress);
    (*env)->DeleteLocalRef(env, packet);
    leave_callback_thread(&thread);
    return status;
}

static allblue_status_t close_driver(void *ctx) {
    driver *d = ctx;
    callback_thread thread = {0};
    if (!enter_callback_thread(&thread)) return ALLBLUE_ERR_INTERNAL;
    JNIEnv *env = thread.env;
    jint status = (*env)->CallIntMethod(env, d->adapter, d->close);
    if ((*env)->ExceptionCheck(env)) status = ALLBLUE_ERR_IO;
    leave_callback_thread(&thread);
    return status;
}

static void destroy(void *ctx) {
    driver *d = ctx;
    callback_thread thread = {0};
    if (enter_callback_thread(&thread)) {
        (*thread.env)->DeleteGlobalRef(thread.env, d->adapter);
        leave_callback_thread(&thread);
    }
    free(d);
}

jlong CUSTOM(open)(JNIEnv *env, jclass type, jobject adapter, jint ownership, jint framing,
                   jint confirmation, jboolean observes, jboolean has_gatt, jboolean observes_mtu) {
    if (!core.open_custom_v2 || !core.custom_sink_disconnect) {
        throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "Native runtime lacks external driver support");
        return 0;
    }
    if (!adapter || ownership < 0 || ownership > 1 || framing < 0 || framing > 1 ||
            confirmation < 0 || confirmation > 2) {
        throw_status(env, ALLBLUE_ERR_INVALID_ARG, "Invalid driver configuration");
        return 0;
    }
    channel *ch = allocate(env, sizeof(*ch));
    if (!ch) return 0;
    driver *d = allocate(env, sizeof(*d));
    if (!d) { free(ch); return 0; }
    jclass klass = (*env)->GetObjectClass(env, adapter);
#define METHOD(slot, name, signature) \
    if (!(d->slot = (*env)->GetMethodID(env, klass, name, signature))) goto failed
    if (!klass) goto failed;
    METHOD(attach, "attach", "(J)I");
    METHOD(detach, "detach", "(J)V");
    METHOD(size, "maxPacketSize", "()I");
    METHOD(ready, "ready", "()Z");
    METHOD(write, "write", "([BJ[I)I");
    METHOD(close, "close", "()I");
    if (has_gatt) {
        METHOD(profile, "profile", "([Ljava/lang/String;[I)I");
        METHOD(read_gatt, "readGatt", "(Ljava/lang/String;Ljava/lang/String;J[B)I");
        METHOD(limits, "limits", "(I[I)I");
    }
#undef METHOD
    d->adapter = (*env)->NewGlobalRef(env, adapter);
    if (!d->adapter) goto failed;
    allblue_custom_gatt_t gatt = custom_gatt_callbacks(observes_mtu);
    allblue_custom_driver_v2_t table = {
        .struct_size = sizeof(table), .driver_ctx = d, .framing = framing, .confirmation = confirmation,
        .observes_submission = observes, .attach = attach, .detach = detach, .max_packet_size = packet_size,
        .is_write_ready = ready, .write_packet = write_packet, .close = close_driver, .destroy = destroy,
        .gatt = has_gatt ? &gatt : NULL
    };
    if (!check(env, core.open_custom_v2(&table, ownership, 0, ALLBLUE_WRITE_DEFAULT, &ch->handle), 0)) {
        free(ch); /* The validated table's destroy callback releases the adapter. */
        return 0;
    }
    return TOKEN(ch);
failed:
    free(d);
    free(ch);
    return 0;
}

void CUSTOM(receive)(JNIEnv *env, jclass type, jlong token, jbyteArray packet, jboolean flow) {
    char *data = copy_array(env, packet, 0);
    if (!data) return;
    allblue_custom_sink_t *sink = HANDLE(allblue_custom_sink_t, token);
    size_t len = (size_t)(*env)->GetArrayLength(env, packet);
    if (flow) core.custom_sink_push_flow_control(sink, (const uint8_t *)data, len);
    else core.custom_sink_push_data(sink, (const uint8_t *)data, len);
    free(data);
}
void CUSTOM(freeSink)(JNIEnv *env, jclass type, jlong token) {
    core.custom_sink_free(HANDLE(allblue_custom_sink_t, token));
}
void CUSTOM(ready)(JNIEnv *env, jclass type, jlong token) {
    core.custom_sink_notify_write_ready(HANDLE(allblue_custom_sink_t, token));
}
void CUSTOM(disconnect)(JNIEnv *env, jclass type, jlong token, jint reason) {
    check(env, core.custom_sink_disconnect(HANDLE(allblue_custom_sink_t, token), reason), 0);
}
jboolean CUSTOM(cancelled)(JNIEnv *env, jclass type, jlong token) {
    const allblue_custom_write_t *request = HANDLE(allblue_custom_write_t, token);
    return request->is_cancelled(request->context);
}
void CUSTOM(submitted)(JNIEnv *env, jclass type, jlong token) {
    const allblue_custom_write_t *request = HANDLE(allblue_custom_write_t, token);
    if (request->submitted) request->submitted(request->context);
}
