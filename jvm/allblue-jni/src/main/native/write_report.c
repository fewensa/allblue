#include "net_args.h"

static jbyteArray report_fields(JNIEnv *env, const allblue_write_report_t *report, jlongArray result) {
    const char *msg = report->status ? core.last_error_message() : NULL;
    jbyteArray diagnostic = msg ? bytes(env, msg, strlen(msg)) : NULL;
    jlong fields[] = {report->outcome, report->confirmation, report->status, (jlong)report->confirmed_bytes,
            report->submitted_unknown_bytes == SIZE_MAX ? -1 : (jlong)report->submitted_unknown_bytes,
            (jlong)report->unsubmitted_bytes, report->observes_submission};
    if (!(*env)->ExceptionCheck(env)) (*env)->SetLongArrayRegion(env, result, 0, 7, fields);
    return diagnostic;
}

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
        if (check(env, status, 0)) diagnostic = report_fields(env, &report, result);
    }
    release(env, sub);
    free(copy);
    return diagnostic;
}

jboolean CORE(supportsTargetedReports)(JNIEnv *env, jclass type) {
    return core.ble_prepared_write_report && core.channel_prepare_write && core.prepared_write_free;
}

jbyteArray CORE(targetedWriteProgress)(JNIEnv *env, jclass type, jlong token, jlong prepared, jbyteArray payload,
                                       jbyteArray uuid, jint response, jint mode, jobject submitted, jlongArray result) {
    if (!core.ble_prepared_write_report || !core.channel_prepare_write || !core.prepared_write_free) {
        throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "Native runtime lacks targeted GATT write reports");
        return NULL;
    }
    if (!payload || !result || (*env)->GetArrayLength(env, result) != 7) {
        raise_java(env, "java/lang/IllegalArgumentException", "Invalid targeted write arguments");
        return NULL;
    }
    allblue_prepared_write_t *ticket = HANDLE(allblue_prepared_write_t, prepared);
    if (!ticket && !check(env, core.channel_prepare_write(HANDLE(channel, token)->handle, &ticket), 0)) return NULL;
    net_args args = {env, NULL};
    size_t length = 0;
    const uint8_t *data = (const uint8_t *)net_bytes(&args, payload, 0, &length);
    const char *id = net_bytes(&args, uuid, 1, NULL);
    subscription *sub = submitted && !(*env)->ExceptionCheck(env) ? subscribe(env, submitted) : NULL;
    jbyteArray diagnostic = NULL;
    if (!(*env)->ExceptionCheck(env)) {
        allblue_write_report_t report = {.struct_size = sizeof(report)};
        allblue_status_t status = core.ble_prepared_write_report(ticket, id, response, mode, data, length,
                sub ? on_complete : NULL, sub, &report);
        if (check(env, status, 0)) diagnostic = report_fields(env, &report, result);
    }
    release(env, sub);
    net_done(&args);
    if (!prepared) core.prepared_write_free(ticket);
    return diagnostic;
}

void CORE(cancelWrites)(JNIEnv *env, jclass type, jlong token) {
    REQUIRE_NET(env, channel_cancel_writes, );
    check(env, core.channel_cancel_writes(HANDLE(channel, token)->handle), 0);
}
