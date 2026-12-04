#include "common.h"
#include <stdatomic.h>

struct Submission {
    napi_threadsafe_function notify;
    napi_ref callback;
    atomic_bool submitted;
    bool delivered;
};

static void deliver(napi_env env, napi_value callback, void *context, void *ignored) {
    (void)ignored;
    Submission *submission = context;
    if (!env || !callback || submission->delivered) return;
    submission->delivered = true;
    napi_value receiver, result;
    napi_get_undefined(env, &receiver);
    if (napi_call_function(env, receiver, callback, 0, NULL, &result) == napi_pending_exception)
        napi_get_and_clear_last_exception(env, &result);
}

static void free_submission(napi_env env, void *data, void *hint) {
    (void)hint;
    Submission *submission = data;
    if (env) napi_delete_reference(env, submission->callback);
    free(submission);
}

static int prepare_submission(napi_env env, Job *job, napi_value callback) {
    if (!callback) return 1;
    napi_valuetype type;
    if (napi_typeof(env, callback, &type) != napi_ok || type != napi_function) {
        fail(env, "Expected a submission callback");
        return 0;
    }
    Submission *submission = calloc(1, sizeof(*submission));
    if (!submission) { fail(env, "Out of memory"); return 0; }
    atomic_init(&submission->submitted, false);
    napi_value label;
    napi_create_string_utf8(env, "ALLBlue write submission", NAPI_AUTO_LENGTH, &label);
    if (napi_create_reference(env, callback, 1, &submission->callback) != napi_ok ||
        napi_create_threadsafe_function(env, callback, NULL, label, 0, 1, submission, free_submission, submission,
            deliver, &submission->notify) != napi_ok) {
        if (submission->callback) napi_delete_reference(env, submission->callback);
        free(submission);
        fail(env, "Cannot register submission callback");
        return 0;
    }
    job->submission = submission;
    return 1;
}

static void submitted(void *context) {
    Submission *submission = context;
    atomic_store(&submission->submitted, true);
    napi_call_threadsafe_function(submission->notify, NULL, napi_tsfn_nonblocking);
}

void settle_write_submission(napi_env env, Job *job) {
    Submission *submission = job->submission;
    if (submission && atomic_load(&submission->submitted)) {
        napi_value callback = NULL;
        napi_get_reference_value(env, submission->callback, &callback);
        deliver(env, callback, submission, NULL);
    }
}

void release_write(Job *job) {
    if (job->write_ticket) job->api.allblue_prepared_write_free(job->write_ticket);
    if (job->submission) napi_release_threadsafe_function(job->submission->notify, napi_tsfn_release);
}

int prepare_write(napi_env env, Job *job, napi_value input, napi_value mode) {
    napi_value payload = input, callback = NULL;
    bool typed = false;
    int64_t value;
    napi_is_typedarray(env, input, &typed);
    if (!typed) {
        napi_value response = property(env, input, "response");
        job->characteristic = net_string(env, &job->arena, property(env, input, "characteristicUuid"));
        job->ble_write = response || job->characteristic;
        job->response = -1;
        if (response) {
            if (!number(env, response, -1, 1, &value)) return 0;
            job->response = (int32_t)value;
        }
        bool pending;
        napi_is_exception_pending(env, &pending);
        if (pending || job->arena.failed) return 0;
        if (job->op == WRITE_REPORT) callback = property(env, input, "onSubmitted");
        payload = property(env, input, "data");
    }
    napi_typedarray_type type;
    void *ptr;
    if (napi_get_typedarray_info(env, payload, &type, &job->length, &ptr, NULL, NULL) != napi_ok ||
        type != napi_uint8_array) { fail(env, "Expected Uint8Array"); return 0; }
    if (!number(env, mode, 0, 1000, &value)) return 0;
    job->mode = (int32_t)value;

    bool prepared = job->api.allblue_channel_prepare_write && job->api.allblue_prepared_write_free &&
        (job->ble_write ? job->api.allblue_ble_prepared_write_report != NULL :
            job->api.allblue_prepared_write_report != NULL);
    if (!prepared && (job->op == WRITE_REPORT || (job->ble_write && !job->api.allblue_ble_write_characteristic))) {
        napi_throw(env, js_error(env, ALLBLUE_ERR_UNSUPPORTED, "Native write reporting is unavailable"));
        return 0;
    }
    // A JS backing store may be transferred or resized while work is queued.
    job->bytes = malloc(job->length ? job->length : 1);
    if (!job->bytes) { fail(env, "Out of memory"); return 0; }
    if (job->length) memcpy(job->bytes, ptr, job->length);
    if (prepared) {
        int status = job->api.allblue_channel_prepare_write(job->channel->raw, &job->write_ticket);
        if (status) {
            napi_throw(env, js_error(env, status, job->api.allblue_last_error_message()));
            return 0;
        }
    }
    return prepare_submission(env, job, callback);
}

void execute_write(Job *job) {
    allblue_channel_t *channel = job->channel->raw;
    if (!job->write_ticket) {
        job->status = job->ble_write ? job->api.allblue_ble_write_characteristic(channel, job->characteristic,
            job->response, job->mode, job->bytes, job->length) :
            job->api.allblue_channel_write(channel, job->bytes, job->length, job->mode);
        return;
    }
    allblue_write_submitted_fn callback = job->submission ? submitted : NULL;
    job->write_report.struct_size = sizeof(job->write_report);
    job->status = job->ble_write ? job->api.allblue_ble_prepared_write_report(job->write_ticket, job->characteristic,
        job->response, job->mode, job->bytes, job->length, callback, job->submission, &job->write_report) :
        job->api.allblue_prepared_write_report(job->write_ticket, job->bytes, job->length, job->mode, callback,
            job->submission, &job->write_report);
    if (job->op == WRITE && !job->status) job->status = job->write_report.status;
}

napi_value write_report_value(napi_env env, Job *job) {
    allblue_write_report_t report = job->write_report;
    napi_value value, unknown, observes;
    if (napi_create_object(env, &value) != napi_ok) return NULL;
    if (report.submitted_unknown_bytes == SIZE_MAX) napi_get_null(env, &unknown);
    else unknown = integer(env, (int64_t)report.submitted_unknown_bytes);
    napi_get_boolean(env, report.observes_submission != 0, &observes);
    napi_set_named_property(env, value, "outcome", integer(env, report.outcome));
    napi_set_named_property(env, value, "confirmation", integer(env, report.confirmation));
    napi_set_named_property(env, value, "confirmedBytes", integer(env, (int64_t)report.confirmed_bytes));
    napi_set_named_property(env, value, "submittedUnknownBytes", unknown);
    napi_set_named_property(env, value, "unsubmittedBytes", integer(env, (int64_t)report.unsubmitted_bytes));
    napi_set_named_property(env, value, "observesSubmission", observes);
    if (report.status) napi_set_named_property(env, value, "error", js_error(env, report.status, job->diagnostic));
    return value;
}

napi_value cancel_writes(napi_env env, napi_callback_info info) {
    napi_value handle, value;
    if (!get_args(env, info, 1, &handle, NULL)) return NULL;
    Channel *channel = channel_arg(env, handle);
    if (!channel) return NULL;
    if (channel->closing || !channel->raw) {
        napi_throw(env, js_error(env, ALLBLUE_ERR_DISCONNECTED, "Channel closed"));
        return NULL;
    }
    if (!channel->api.allblue_channel_cancel_writes) {
        napi_throw(env, js_error(env, ALLBLUE_ERR_UNSUPPORTED, "Native write cancellation is unavailable"));
        return NULL;
    }
    int status = channel->api.allblue_channel_cancel_writes(channel->raw);
    if (status) {
        napi_throw(env, js_error(env, status, channel->api.allblue_last_error_message()));
        return NULL;
    }
    napi_get_undefined(env, &value);
    return value;
}
