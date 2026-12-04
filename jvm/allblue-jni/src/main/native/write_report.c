#include "net_args.h"

jlong CORE(prepareWrite)(JNIEnv *env, jclass type, jlong token) {
    // Older ABI v1 libraries retain their original untracked async I/O path.
    if (!core.channel_prepare_write || !core.prepared_write_report || !core.prepared_write_free) return 0;
    allblue_prepared_write_t *ticket = NULL;
    check(env, core.channel_prepare_write(HANDLE(channel, token)->handle, &ticket), 0);
    return TOKEN(ticket);
}

void CORE(freePrepared)(JNIEnv *env, jclass type, jlong ticket) {
    core.prepared_write_free(HANDLE(allblue_prepared_write_t, ticket));
}

jbyteArray CORE(writeProgress)(JNIEnv *env, jclass type, jlong token, jlong ticket, jbyteArray payload, jobject direct,
                              jint offset, jint length, jint mode, jobject submitted, jlongArray result) {
    REQUIRE_NET(env, channel_write_report_v2, NULL);
    jlong capacity = direct ? (*env)->GetDirectBufferCapacity(env, direct) :
            payload ? (*env)->GetArrayLength(env, payload) : -1;
    if (!result || (*env)->GetArrayLength(env, result) != 7 || offset < 0 || length < 0 ||
            (jlong)offset + length > capacity) {
        raise_java(env, "java/lang/IllegalArgumentException", "Invalid write range or report storage");
        return NULL;
    }
    uint8_t *copy = NULL;
    const uint8_t *data = NULL;
    if (length && direct) {
        uint8_t *base = (*env)->GetDirectBufferAddress(env, direct);
        if (!base) { raise_java(env, "java/lang/IllegalArgumentException", "Unavailable direct buffer"); return NULL; }
        data = base + offset;
    } else if (length) {
        copy = allocate(env, (size_t)length);
        if (!copy) return NULL;
        (*env)->GetByteArrayRegion(env, payload, offset, length, (jbyte *)copy);
        if ((*env)->ExceptionCheck(env)) { free(copy); return NULL; }
        data = copy;
    }
    subscription *sub = submitted ? subscribe(env, submitted) : NULL;
    jbyteArray diagnostic = NULL;
    if (!submitted || sub) {
        allblue_write_report_t report = {.struct_size = sizeof(report)};
        allblue_write_submitted_fn notify = sub ? on_complete : NULL;
        allblue_status_t status = ticket
                ? core.prepared_write_report(HANDLE(allblue_prepared_write_t, ticket), data, (size_t)length,
                        mode, notify, sub, &report)
                : core.channel_write_report_v2(HANDLE(channel, token)->handle, data, (size_t)length,
                        mode, notify, sub, &report);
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
    free(copy);
    return diagnostic;
}

void CORE(cancelWrites)(JNIEnv *env, jclass type, jlong token) {
    REQUIRE_NET(env, channel_cancel_writes, );
    check(env, core.channel_cancel_writes(HANDLE(channel, token)->handle), 0);
}
