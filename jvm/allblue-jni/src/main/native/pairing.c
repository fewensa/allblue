#include "bridge.h"

static int supported(void) {
    return core.request_access_with_pairing_dialog && core.pairing_dialog_new && core.pairing_dialog_take &&
        core.pairing_dialog_reply && core.pairing_prompt_free && core.pairing_dialog_cancel && core.pairing_dialog_free &&
        core.access_result_status && core.access_result_endpoint && core.access_result_free;
}

jlong CORE(pairingCreate)(JNIEnv *env, jclass type, jlong timeout) {
    if (!supported()) {
        throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "Native managed pairing is unavailable");
        return 0;
    }
    if (timeout <= 0 || timeout > UINT32_MAX) {
        throw_status(env, ALLBLUE_ERR_INVALID_ARG, "Invalid Classic pairing timeout");
        return 0;
    }
    allblue_pairing_dialog_t *dialog = NULL;
    if (!check(env, core.pairing_dialog_new((uint32_t)timeout, &dialog), 0)) return 0;
    return TOKEN(dialog);
}

jlong pair_classic(JNIEnv *env, const allblue_classic_open_opts_t *options, jlong dialog) {
    allblue_endpoint_t target = {sizeof(target), ALLBLUE_TRANSPORT_CLASSIC, options};
    allblue_access_request_t request = {
        .struct_size = sizeof(request), .operation = ALLBLUE_ACCESS_PAIR, .endpoint = &target,
    };
    allblue_access_result_t *result = NULL;
    if (!check(env, core.request_access_with_pairing_dialog(
            &request, HANDLE(allblue_pairing_dialog_t, dialog), &result), 0)) {
        if (result) core.access_result_free(result);
        return 0;
    }
    if (!result) throw_status(env, ALLBLUE_ERR_INTERNAL, "Missing native Access result");
    return TOKEN(result);
}

jobject CORE(pairingTake)(JNIEnv *env, jclass type, jlong dialog) {
    allblue_pairing_prompt_t *prompt = NULL;
    if (!check(env, core.pairing_dialog_take(HANDLE(allblue_pairing_dialog_t, dialog), &prompt), 0) || !prompt)
        return NULL;
    jobject result = NULL;
    jclass cls = (*env)->FindClass(env, "io/allblue/jni/PairingRecord");
    if (cls) {
        jmethodID ctor = (*env)->GetMethodID(env, cls, "<init>", "(JII[B[B)V");
        if (ctor) {
            jbyteArray peer = bytes(env, prompt->device_id, strlen(prompt->device_id));
            jbyteArray display = NULL;
            if (prompt->display_pin && !(*env)->ExceptionCheck(env))
                display = bytes(env, prompt->display_pin, strlen(prompt->display_pin));
            if (!(*env)->ExceptionCheck(env))
                result = (*env)->NewObject(env, cls, ctor, (jlong)prompt->ticket,
                        (jint)prompt->kind, (jint)prompt->passkey_or_minus_one, peer, display);
        }
    }
    core.pairing_prompt_free(prompt);
    return result;
}

void CORE(pairingReply)(JNIEnv *env, jclass type, jlong dialog, jlong ticket, jint decision, jbyteArray pin) {
    char *text = pin ? copy_array(env, pin, 1) : NULL;
    if (!(*env)->ExceptionCheck(env))
        check(env, core.pairing_dialog_reply(HANDLE(allblue_pairing_dialog_t, dialog), (uint64_t)ticket,
                decision, text), 0);
    free(text);
}

void CORE(pairingCancel)(JNIEnv *env, jclass type, jlong dialog) {
    core.pairing_dialog_cancel(HANDLE(allblue_pairing_dialog_t, dialog));
}
void CORE(pairingFree)(JNIEnv *env, jclass type, jlong dialog) {
    core.pairing_dialog_free(HANDLE(allblue_pairing_dialog_t, dialog));
}
