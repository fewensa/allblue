#include "bridge.h"
#include "contract_peer.h"

void *fixture_open(Peer **peer, int cap, int mode, int mtu, int fallback);
void *fixture_hid(Peer **peer, int features);
int fixture_control(Peer *, const char *, int, int, const uint8_t *, size_t);

JNIEXPORT jlongArray JNICALL Java_contract_Peer_open(JNIEnv *env, jclass type, jint cap, jint mode,
                                                       jint mtu, jboolean fallback, jint features) {
    (void)type;
    Peer *peer = NULL;
    void *handle = NULL;
    if (features >= 0) handle = fixture_hid(&peer, features);
    else {
        channel *owner = calloc(1, sizeof(*owner));
        if (!owner) return NULL;
        owner->handle = fixture_open(&peer, cap, mode, mtu, fallback);
        if (!owner->handle) { free(owner); return NULL; }
        handle = owner;
    }
    jlongArray result = (*env)->NewLongArray(env, 2);
    if (result) {
        jlong values[2] = {TOKEN(peer), TOKEN(handle)};
        (*env)->SetLongArrayRegion(env, result, 0, 2, values);
    }
    return result;
}

JNIEXPORT jint JNICALL Java_contract_Peer_control(JNIEnv *env, jclass type, jlong address, jstring operation,
                                                   jint a, jint b, jbyteArray payload) {
    (void)type;
    const char *op = (*env)->GetStringUTFChars(env, operation, NULL);
    if (!op) return -1;
    Peer *peer = HANDLE(Peer, address);
    int status = 0;
    if (!strcmp(op, "join")) contract_join(peer);
    else if (!strcmp(op, "free")) contract_free(peer);
    else {
        jsize size = (*env)->GetArrayLength(env, payload);
        jbyte *data = (*env)->GetByteArrayElements(env, payload, NULL);
        status = fixture_control(peer, op, a, b, (const uint8_t *)data, (size_t)size);
        if (data) (*env)->ReleaseByteArrayElements(env, payload, data, JNI_ABORT);
    }
    (*env)->ReleaseStringUTFChars(env, operation, op);
    return status;
}
