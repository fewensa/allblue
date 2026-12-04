#include "net_args.h"

jbyteArray CORE(writeReport)(JNIEnv *env, jclass type, jlong token, jbyteArray payload, jint mode,
                             jobject submitted, jlongArray result) {
    REQUIRE_NET(env, channel_write_report_v2, NULL);
    if (!result || (*env)->GetArrayLength(env, result) != 7) {
        raise_java(env, "java/lang/IllegalArgumentException", "Invalid write report storage");
        return NULL;
    }
    char *data = copy_array(env, payload, 0);
    if (!data) return NULL;
    subscription *sub = submitted ? subscribe(env, submitted) : NULL;
    jbyteArray diagnostic = NULL;
    if (!submitted || sub) {
        allblue_write_report_t report = {.struct_size = sizeof(report)};
        allblue_status_t status = core.channel_write_report_v2(HANDLE(channel, token)->handle,
                (const uint8_t *)data, (size_t)(*env)->GetArrayLength(env, payload), mode,
                sub ? on_complete : NULL, sub, &report);
        if (check(env, status, 0)) {
            const char *msg = report.status ? core.last_error_message() : NULL;
            if (msg) diagnostic = bytes(env, msg, strlen(msg));
            jlong fields[] = {report.outcome, report.confirmation, report.status, (jlong)report.confirmed_bytes,
                    report.submitted_unknown_bytes == SIZE_MAX ? -1 : (jlong)report.submitted_unknown_bytes,
                    (jlong)report.unsubmitted_bytes, report.observes_submission};
            if (!(*env)->ExceptionCheck(env)) (*env)->SetLongArrayRegion(env, result, 0, 7, fields);
        }
    }
    release(env, sub);
    free(data);
    return diagnostic;
}

void CORE(cancelWrites)(JNIEnv *env, jclass type, jlong token) {
    REQUIRE_NET(env, channel_cancel_writes, );
    check(env, core.channel_cancel_writes(HANDLE(channel, token)->handle), 0);
}
