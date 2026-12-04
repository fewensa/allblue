#include "net_args.h"

subscription *subscribe(JNIEnv *env, jobject events) {
    subscription *sub = allocate(env, sizeof(*sub));
    if (!sub) return NULL;
    if (!events) raise_java(env, "java/lang/NullPointerException", "Missing callback");
    else sub->events = (*env)->NewGlobalRef(env, events);
    if (!sub->events) { free(sub); return NULL; }
    return sub;
}

void release(JNIEnv *env, subscription *sub) {
    if (sub) {
        (*env)->DeleteGlobalRef(env, sub->events);
        free(sub);
    }
}

int enter_callback_thread(callback_thread *thread) {
    jint status = (*vm)->GetEnv(vm, (void **)&thread->env, JNI_VERSION_1_6);
    if (status == JNI_EDETACHED) {
#ifdef __ANDROID__
        status = (*vm)->AttachCurrentThreadAsDaemon(vm, &thread->env, NULL);
#else
        status = (*vm)->AttachCurrentThreadAsDaemon(vm, (void **)&thread->env, NULL);
#endif
        thread->attached = status == JNI_OK;
    }
    return status == JNI_OK;
}

void leave_callback_thread(callback_thread *thread) {
    JNIEnv *env = thread->env;
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    if (thread->attached) (*vm)->DetachCurrentThread(vm);
}

void on_report(uint8_t id, const uint8_t *data, size_t size, void *ctx) {
    callback_thread t = {0};
    if (!enter_callback_thread(&t)) return;
    JNIEnv *env = t.env;
    jbyteArray packet = bytes(env, data, size);
    if (packet && !(*env)->ExceptionCheck(env))
        (*env)->CallVoidMethod(env, ((subscription *)ctx)->events, packet_method, (jint)id, packet);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    (*env)->DeleteLocalRef(env, packet);
    leave_callback_thread(&t);
}

void on_data(const uint8_t *data, size_t size, void *ctx) { on_report(0, data, size, ctx); }

void on_packet(const uint8_t *data, size_t size, const char *service, const char *characteristic, void *ctx) {
    callback_thread t = {0};
    if (!enter_callback_thread(&t)) return;
    JNIEnv *env = t.env;
    jbyteArray packet = bytes(env, data, size);
    jstring sid = NULL, cid = NULL;
    // Canonical UUID strings contain only ASCII.
    if (service && !(*env)->ExceptionCheck(env)) sid = (*env)->NewStringUTF(env, service);
    if (characteristic && !(*env)->ExceptionCheck(env)) cid = (*env)->NewStringUTF(env, characteristic);
    if (packet && !(*env)->ExceptionCheck(env))
        (*env)->CallVoidMethod(env, ((subscription *)ctx)->events, received_packet_method, packet, sid, cid);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    (*env)->DeleteLocalRef(env, cid);
    (*env)->DeleteLocalRef(env, sid);
    (*env)->DeleteLocalRef(env, packet);
    leave_callback_thread(&t);
}

void on_detail(const allblue_packet_detail_t *p, void *ctx) {
    callback_thread t = {0};
    if (!enter_callback_thread(&t)) return;
    JNIEnv *env = t.env;
    if ((*env)->PushLocalFrame(env, 5) == 0) {
        jbyteArray packet = bytes(env, p->data, p->length);
        const char *fields[] = {p->service_uuid, p->characteristic_uuid, p->remote_ip, p->source};
        jstring values[4] = {0};
        for (size_t i = 0; i < 4 && !(*env)->ExceptionCheck(env); ++i)
            if (fields[i]) values[i] = (*env)->NewStringUTF(env, fields[i]);
        if (packet && !(*env)->ExceptionCheck(env))
            (*env)->CallVoidMethod(env, ((subscription *)ctx)->events, detail_method, packet,
                values[0], values[1], (jint)p->kind, values[2], (jint)p->remote_port, values[3]);
        (*env)->PopLocalFrame(env, NULL);
    }
    leave_callback_thread(&t);
}

void on_complete(void *ctx) {
    callback_thread t = {0};
    if (!enter_callback_thread(&t)) return;
    (*t.env)->CallVoidMethod(t.env, ((subscription *)ctx)->events, complete_method);
    leave_callback_thread(&t);
}

void on_state(int32_t state, void *ctx) {
    callback_thread t = {0};
    if (!enter_callback_thread(&t)) return;
    (*t.env)->CallVoidMethod(t.env, ((subscription *)ctx)->events, state_method, (jint)state);
    leave_callback_thread(&t);
}

void on_flow(const uint8_t *data, size_t size, int32_t *credits, int32_t *mtu, void *ctx) {
    *credits = 0;
    *mtu = 0;
    callback_thread t = {0};
    if (!enter_callback_thread(&t)) return;
    JNIEnv *env = t.env;
    jbyteArray packet = bytes(env, data, size);
    if (packet && !(*env)->ExceptionCheck(env)) {
        jlong decision = (*env)->CallLongMethod(env, ((subscription *)ctx)->events, flow_method, packet);
        if (!(*env)->ExceptionCheck(env)) {
            *credits = (int32_t)((uint64_t)decision >> 32);
            *mtu = (int32_t)decision;
        }
    }
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    (*env)->DeleteLocalRef(env, packet);
    leave_callback_thread(&t);
}

static void deliver_device(const void *device, int is_hid, void *ctx) {
    callback_thread t = {0};
    if (!enter_callback_thread(&t)) return;
    JNIEnv *env = t.env;
    jobject record = is_hid ? hid_record(env, device) : core_record(env, device);
    if (record && !(*env)->ExceptionCheck(env))
        (*env)->CallVoidMethod(env, ((subscription *)ctx)->events, device_method, record);
    if ((*env)->ExceptionCheck(env)) (*env)->ExceptionClear(env);
    (*env)->DeleteLocalRef(env, record);
    leave_callback_thread(&t);
}

void net_found(const allblue_net_detail_t *d, void *ctx) {
    callback_thread t = {0};
    if (!enter_callback_thread(&t)) return;
    net_deliver(t.env, ((subscription *)ctx)->events, d);
    leave_callback_thread(&t);
}

void on_device(const allblue_device_t *device, void *ctx) { deliver_device(device, 0, ctx); }
void on_hid_device(const allblue_hid_info_t *device, void *ctx) { deliver_device(device, 1, ctx); }

JNIEXPORT void JNICALL Java_io_allblue_jni_NativeResource_releaseDrainedWatch(JNIEnv *env, jclass type, jlong token) {
    release(env, HANDLE(subscription, token));
}
