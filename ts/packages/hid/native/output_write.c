#include "common.h"
#include <stdatomic.h>

struct HidSubmission {
    napi_threadsafe_function notify;
    napi_ref callback;
    atomic_bool submitted;
    bool delivered;
};

static void deliver(napi_env env, napi_value callback, void *context, void *ignored) {
    (void)ignored;
    HidSubmission *submission = context;
    if (!env || !callback || submission->delivered) return;
    submission->delivered = true;
    napi_value receiver, result;
    napi_get_undefined(env, &receiver);
    if (napi_call_function(env, receiver, callback, 0, NULL, &result) == napi_pending_exception)
        napi_get_and_clear_last_exception(env, &result);
}

static void free_submission(napi_env env, void *data, void *hint) {
    (void)hint;
    HidSubmission *submission = data;
    if (env) napi_delete_reference(env, submission->callback);
    free(submission);
}

static int prepare_submission(napi_env env, HidJob *job, napi_value callback) {
    if (!callback) return 1;
    napi_valuetype type;
    if (napi_typeof(env, callback, &type) != napi_ok || type != napi_function) {
        hid_fail(env, "Expected a submission callback");
        return 0;
    }
    HidSubmission *submission = calloc(1, sizeof(*submission));
    if (!submission) { hid_fail(env, "Out of memory"); return 0; }
    atomic_init(&submission->submitted, false);
    napi_value label;
    napi_create_string_utf8(env, "ALLBlue HID output submission", NAPI_AUTO_LENGTH, &label);
    if (napi_create_reference(env, callback, 1, &submission->callback) != napi_ok ||
        napi_create_threadsafe_function(env, callback, NULL, label, 0, 1, submission, free_submission, submission,
            deliver, &submission->notify) != napi_ok) {
        if (submission->callback) napi_delete_reference(env, submission->callback);
        free(submission);
        hid_fail(env, "Cannot register submission callback");
        return 0;
    }
    job->submission = submission;
    return 1;
}

static void submitted(void *context) {
    HidSubmission *submission = context;
    atomic_store(&submission->submitted, true);
    napi_call_threadsafe_function(submission->notify, NULL, napi_tsfn_nonblocking);
}

void hid_settle_output_submission(napi_env env, HidJob *job) {
    HidSubmission *submission = job->submission;
    if (submission && atomic_load(&submission->submitted)) {
        napi_value callback = NULL;
        napi_get_reference_value(env, submission->callback, &callback);
        deliver(env, callback, submission, NULL);
    }
}

void hid_release_output(HidJob *job) {
    if (job->write_ticket) job->api.allblue_hid_prepared_write_free(job->write_ticket);
    if (job->submission) napi_release_threadsafe_function(job->submission->notify, napi_tsfn_release);
}

int hid_prepare_output(napi_env env, HidJob *job, napi_value callback) {
    bool prepared = job->api.allblue_hid_prepare_output_write && job->api.allblue_hid_prepared_write_free &&
        job->api.allblue_hid_prepared_output_write_report;
    if (!prepared) {
        if (job->op == HID_OP_WRITE_OUTPUT) return 1;
        napi_throw(env, hid_js_error(env, ALLBLUE_HID_ERR_UNSUPPORTED, "Native HID write reporting is unavailable"));
        return 0;
    }
    int status = job->api.allblue_hid_prepare_output_write(job->device->raw, &job->write_ticket);
    if (status) {
        napi_throw(env, hid_js_error(env, status, job->api.allblue_hid_last_error_message()));
        return 0;
    }
    if (callback) {
        napi_valuetype type;
        if (napi_typeof(env, callback, &type) != napi_ok) return 0;
        if (type == napi_undefined) callback = NULL;
    }
    return prepare_submission(env, job, callback);
}

void hid_execute_output(HidJob *job) {
    if (!job->write_ticket) {
        job->status = job->api.allblue_hid_write_output_report(job->device->raw, job->report_id,
            job->bytes, job->length, &job->count);
        return;
    }
    allblue_hid_submitted_fn callback = job->submission ? submitted : NULL;
    job->write_report.struct_size = sizeof(job->write_report);
    job->status = job->api.allblue_hid_prepared_output_write_report(job->write_ticket, job->report_id,
        job->bytes, job->length, callback, job->submission, &job->write_report);
    if (job->op == HID_OP_WRITE_OUTPUT && !job->status) {
        job->status = job->write_report.status;
        job->count = job->write_report.confirmed_bytes;
    }
}

napi_value hid_output_report_value(napi_env env, HidJob *job) {
    allblue_hid_write_report_t report = job->write_report;
    napi_value value, unknown, observes;
    if (napi_create_object(env, &value) != napi_ok) return NULL;
    if (report.submitted_unknown_bytes == SIZE_MAX) napi_get_null(env, &unknown);
    else unknown = hid_int(env, (int64_t)report.submitted_unknown_bytes);
    napi_get_boolean(env, report.observes_submission != 0, &observes);
    napi_set_named_property(env, value, "reportId", hid_int(env, job->report_id));
    napi_set_named_property(env, value, "outcome", hid_int(env, report.outcome));
    napi_set_named_property(env, value, "confirmation", hid_int(env, report.confirmation));
    napi_set_named_property(env, value, "confirmedBytes", hid_int(env, (int64_t)report.confirmed_bytes));
    napi_set_named_property(env, value, "submittedUnknownBytes", unknown);
    napi_set_named_property(env, value, "unsubmittedBytes", hid_int(env, (int64_t)report.unsubmitted_bytes));
    napi_set_named_property(env, value, "observesSubmission", observes);
    if (report.status) napi_set_named_property(env, value, "error", hid_js_error(env, report.status, job->diagnostic));
    return value;
}

napi_value hid_cancel_writes(napi_env env, napi_callback_info info) {
    napi_value handle, value;
    if (!hid_get_args(env, info, 1, &handle, NULL)) return NULL;
    HidDevice *device = hid_device_arg(env, handle);
    if (!device) return NULL;
    if (device->closing || !device->raw) {
        napi_throw(env, hid_js_error(env, ALLBLUE_HID_ERR_DISCONNECTED, "HID device closed"));
        return NULL;
    }
    if (!device->api.allblue_hid_cancel_writes) {
        napi_throw(env, hid_js_error(env, ALLBLUE_HID_ERR_UNSUPPORTED, "Native HID write cancellation is unavailable"));
        return NULL;
    }
    int status = device->api.allblue_hid_cancel_writes(device->raw);
    if (status) {
        napi_throw(env, hid_js_error(env, status, device->api.allblue_hid_last_error_message()));
        return NULL;
    }
    napi_get_undefined(env, &value);
    return value;
}
