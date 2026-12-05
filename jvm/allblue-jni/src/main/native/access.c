#include "bridge.h"

static jlong access(JNIEnv *env, jint operation, jint transport, const allblue_endpoint_t *target,
        jlong control, jboolean interactive) {
    allblue_status_t (*evaluate)(const allblue_access_request_t *, allblue_access_result_t **) =
        interactive ? core.request_access : core.access_status;
    if (!evaluate || !core.access_result_status || !core.access_result_endpoint || !core.access_result_free) {
        throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "Native Access operations are unavailable");
        return 0;
    }
    allblue_access_request_t request = {
        .struct_size = sizeof(request), .operation = operation, .transport = transport,
        .endpoint = target, .control = HANDLE(allblue_open_control_t, control),
    };
    allblue_access_result_t *result = NULL;
    if (!check(env, evaluate(&request, &result), 0)) {
        if (result) core.access_result_free(result);
        return 0;
    }
    if (!result) throw_status(env, ALLBLUE_ERR_INTERNAL, "Missing native Access result");
    return TOKEN(result);
}

jlong endpoint_operation(JNIEnv *env, int32_t kind, const void *options, jlong control,
        jboolean interactive, jint operation, channel *ch) {
    if (operation != 0) {
        allblue_endpoint_t endpoint = {sizeof(endpoint), kind, options};
        return access(env, operation, 0, &endpoint, control, interactive);
    }
    return check(env, open_endpoint(env, kind, options, control, interactive, &ch->handle), 0) ? TOKEN(ch) : 0;
}

jlong CORE(discoveryAccess)(JNIEnv *env, jclass type, jint transport, jlong control, jboolean interactive) {
    return access(env, ALLBLUE_ACCESS_DISCOVER, transport, NULL, control, interactive);
}

jlong CORE(localNetworkAccess)(JNIEnv *env, jclass type, jlong control, jboolean interactive) {
    return access(env, ALLBLUE_ACCESS_LOCAL_NETWORK, 0, NULL, control, interactive);
}

jint CORE(supportedTransports)(JNIEnv *env, jclass type) {
    (void)env;
    (void)type;
    return core.supported_transports ? (jint)core.supported_transports() : -1;
}

jobject CORE(consumeAccess)(JNIEnv *env, jclass type, jlong token, jint expected_kind) {
    allblue_access_result_t *result = HANDLE(allblue_access_result_t, token);
    if (!result) {
        throw_status(env, ALLBLUE_ERR_INTERNAL, "Missing Access receipt");
        return NULL;
    }
    jint status = core.access_result_status(result);
    jobject value = NULL;
    const char *identity = NULL, *protocol = NULL;
    if (status == ALLBLUE_ACCESS_READY && expected_kind != 0) {
        const allblue_endpoint_t *ep = core.access_result_endpoint(result);
        if (!ep || ep->kind != expected_kind || !ep->options) {
            throw_status(env, ALLBLUE_ERR_INTERNAL, "Missing prepared Access endpoint");
            goto done;
        }
        switch (ep->kind) {
        case 1: identity = ((const allblue_ble_open_opts_t *)ep->options)->device_id; break;
        case 2: {
            const allblue_classic_open_opts_t *classic = ep->options;
            identity = classic->device_id;
            protocol = classic->mfi_protocol;
            break;
        }
        case 3: identity = ((const allblue_usb_open_opts_t *)ep->options)->device_id; break;
        case 4: identity = ((const allblue_serial_open_opts_t *)ep->options)->path; break;
        }
    }

    jclass cls = (*env)->FindClass(env, "io/allblue/jni/AccessRecord");
    if (!cls) goto done;
    jmethodID ctor = (*env)->GetMethodID(env, cls, "<init>", "(I[B[B[B)V");
    if (!ctor) goto done;
    jbyteArray id_bytes = identity ? bytes(env, identity, strlen(identity)) : NULL;
    if ((*env)->ExceptionCheck(env)) goto done;
    jbyteArray protocol_bytes = protocol ? bytes(env, protocol, strlen(protocol)) : NULL;
    if ((*env)->ExceptionCheck(env)) goto done;
    const char *message = core.access_result_message ? core.access_result_message(result) : NULL;
    jbyteArray message_bytes = message ? bytes(env, message, strlen(message)) : NULL;
    if (!(*env)->ExceptionCheck(env))
        value = (*env)->NewObject(env, cls, ctor, status, id_bytes, protocol_bytes, message_bytes);
done:
    core.access_result_free(result);
    return value;
}
