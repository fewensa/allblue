#include "common.h"

static void capture_failure(HidJob *j) {
    if (j->status != ALLBLUE_HID_OK || (j->op == HID_OP_WRITE_REPORT && j->write_report.status)) {
        const char *why = j->api.allblue_hid_last_error_message();
        snprintf(j->diagnostic, sizeof(j->diagnostic), "%s", why ? why : "Native HID operation failed");
    }
}

static void interrupt_io(void *data) {
    HidJob *j = data;
    j->status = j->api.allblue_hid_close(j->device->raw);
    capture_failure(j);
}

static void execute(napi_env env, void *data) {
    (void)env;
    HidJob *j = data;
    allblue_hid_device_t *dev = j->device ? j->device->raw : NULL;
    switch (j->op) {
    case HID_OP_OPEN:
        j->status = j->open_control
            ? j->api.allblue_hid_open_with_control(j->path, j->open_control, &j->device->raw)
            : j->api.allblue_hid_open(j->path, &j->device->raw);
        break;
    case HID_OP_LOOPBACK:
        j->status = hid_open_loopback(&j->api, &j->device->raw);
        break;
    case HID_OP_DEVICES:
        j->status = j->api.allblue_hid_devices(NULL, NULL, &j->devices, &j->count);
        break;
    case HID_OP_WRITE_OUTPUT: case HID_OP_WRITE_REPORT:
        hid_execute_output(j);
        break;
    case HID_OP_READ_INPUT:
        j->status = j->api.allblue_hid_read_input_report(
            dev, &j->out_report_id, j->bytes, j->length, j->timeout_ms, &j->count);
        break;
    case HID_OP_CLEAR:
        j->status = j->api.allblue_hid_clear_read_buffer(dev);
        break;
    case HID_OP_SEND_FEATURE:
        j->status = j->api.allblue_hid_send_feature_report(
            dev, j->report_id, j->bytes, j->length);
        break;
    case HID_OP_GET_FEATURE:
        j->status = j->api.allblue_hid_get_feature_report(
            dev, j->report_id, j->bytes, j->length, &j->count);
        break;
    case HID_OP_CLOSE:
        if (j->interrupt) {
            uv_sem_wait(&j->ready);
            if (j->interrupt_started) {
                uv_thread_join(&j->closer);
                return;
            }
        }
        j->status = j->api.allblue_hid_close(dev);
        break;
    default:
        j->status = ALLBLUE_HID_ERR_INVALID_ARG;
        break;
    }
    capture_failure(j);
}

static void discard(napi_env env, HidJob *j) {
    if (j->interrupt) uv_sem_destroy(&j->ready);
    hid_release_output(j);
    if (j->owner) {
        hid_release_device_user(j->device);
        napi_delete_reference(env, j->owner);
    } else if (j->device) {
        hid_abandon_device(j->device);
    }
    if (j->devices) j->api.allblue_hid_devices_free(j->devices, j->count);
    if (j->open_token) napi_delete_reference(env, j->open_token);
    free(j->path);
    free(j->bytes);
    if (j->work) napi_delete_async_work(env, j->work);
    free(j);
}

static void complete(napi_env env, napi_status status, void *data) {
    HidJob *j = data;
    napi_value value = NULL;
    napi_get_undefined(env, &value);
    if (j->op == HID_OP_CLOSE && j->device) j->device->closed = true;
    if (j->op == HID_OP_WRITE_REPORT) hid_settle_output_submission(env, j);
    if (status != napi_ok || j->status != ALLBLUE_HID_OK) {
        value = hid_js_error(env, j->status ? j->status : ALLBLUE_HID_ERR_INTERNAL, j->diagnostic);
        napi_reject_deferred(env, j->promise, value);
    } else {
        if (j->op == HID_OP_OPEN || j->op == HID_OP_LOOPBACK) {
            if (hid_attach_device(env, j->device, &value)) {
                j->device = NULL;
            } else {
                value = NULL;
            }
        } else if (j->op == HID_OP_DEVICES) {
            napi_create_array_with_length(env, j->count, &value);
            for (size_t i = 0; i < j->count; ++i) {
                napi_set_element(env, value, (uint32_t)i, hid_info_to_js(env, &j->devices[i]));
            }
        } else if (j->op == HID_OP_WRITE_OUTPUT) {
            value = hid_int(env, (int64_t)j->count);
        } else if (j->op == HID_OP_WRITE_REPORT) {
            value = hid_output_report_value(env, j);
        } else if (j->op == HID_OP_READ_INPUT) {
            napi_value data_arr = hid_bytes(env, j->bytes, j->count);
            if (data_arr && napi_create_object(env, &value) == napi_ok) {
                napi_set_named_property(env, value, "reportId", hid_int(env, j->out_report_id));
                napi_set_named_property(env, value, "data", data_arr);
            } else {
                value = NULL;
            }
        } else if (j->op == HID_OP_GET_FEATURE) {
            value = hid_bytes(env, j->bytes, j->count);
        }
        if (value) {
            napi_resolve_deferred(env, j->promise, value);
        } else {
            napi_reject_deferred(
                env, j->promise, hid_js_error(env, ALLBLUE_HID_ERR_INTERNAL, "Cannot allocate result"));
        }
    }
    discard(env, j);
}

static int prepare_payload(napi_env env, HidJob *j, napi_value payload_val) {
    napi_typedarray_type type;
    void *ptr = NULL;
    if (napi_get_typedarray_info(env, payload_val, &type, &j->length, &ptr, NULL, NULL) != napi_ok ||
        type != napi_uint8_array) {
        hid_fail(env, "Expected Uint8Array");
        return 0;
    }
    j->bytes = malloc(j->length ? j->length : 1);
    if (!j->bytes) {
        hid_fail(env, "Out of memory");
        return 0;
    }
    if (j->length) memcpy(j->bytes, ptr, j->length);
    return 1;
}

static int prepare(napi_env env, HidJob *j, napi_value *args) {
    int64_t n = 0;
    if (j->op == HID_OP_DEVICES) return 1;
    if (j->op == HID_OP_OPEN || j->op == HID_OP_LOOPBACK) {
        j->device = calloc(1, sizeof(HidDevice));
        if (!j->device) {
            hid_fail(env, "Out of memory");
            return 0;
        }
        j->device->api = j->api;
        if (!hid_track_device(env, j->device)) return 0;
        if (j->op == HID_OP_OPEN) {
            j->path = hid_string_copy(env, args[2]);
            if (!j->path) {
                hid_fail(env, "Expected HID device ID or path");
                return 0;
            }
            if (!hid_prepare_open_control(env, j, args[3])) return 0;
        }
        return 1;
    }

    HidDevice *d = hid_device_arg(env, args[1]);
    if (!d) return 0;
    if (d->closing) {
        napi_throw(env, hid_js_error(env, ALLBLUE_HID_ERR_DISCONNECTED, "HID device closed"));
        return 0;
    }
    if (napi_create_reference(env, args[1], 1, &j->owner) != napi_ok) return 0;
    j->device = d;
    ++d->users;

    if (j->op == HID_OP_WRITE_OUTPUT || j->op == HID_OP_WRITE_REPORT || j->op == HID_OP_SEND_FEATURE) {
        if (!hid_number(env, args[2], 0, 255, &n)) return 0;
        j->report_id = (uint8_t)n;
        napi_value payload = args[3], callback = NULL;
        if (j->op == HID_OP_WRITE_REPORT &&
            (napi_get_named_property(env, args[3], "data", &payload) != napi_ok ||
            napi_get_named_property(env, args[3], "onSubmitted", &callback) != napi_ok)) {
            hid_fail(env, "Expected HID report options");
            return 0;
        }
        return prepare_payload(env, j, payload) &&
            (j->op == HID_OP_SEND_FEATURE || hid_prepare_output(env, j, callback));
    }
    if (j->op == HID_OP_READ_INPUT) {
        if (!hid_number(env, args[2], 0, UINT32_MAX, &n)) return 0;
        j->length = (size_t)n;
        if (!hid_number(env, args[3], -1, INT32_MAX, &n)) return 0;
        j->timeout_ms = n;
        j->bytes = malloc(j->length ? j->length : 1);
        if (!j->bytes) {
            hid_fail(env, "Out of memory");
            return 0;
        }
        return 1;
    }
    if (j->op == HID_OP_GET_FEATURE) {
        if (!hid_number(env, args[2], 0, 255, &n)) return 0;
        j->report_id = (uint8_t)n;
        if (!hid_number(env, args[3], 0, UINT32_MAX, &n)) return 0;
        j->length = (size_t)n;
        j->bytes = malloc(j->length ? j->length : 1);
        if (!j->bytes) {
            hid_fail(env, "Out of memory");
            return 0;
        }
        return 1;
    }
    return 1;
}

napi_value hid_run_job(napi_env env, napi_callback_info info) {
    napi_value args[4], label = NULL, promise = NULL;
    void *ctx = NULL;
    int64_t op = 0;
    if (!hid_get_args(env, info, 4, args, &ctx) ||
        !hid_number(env, args[0], HID_OP_OPEN, HID_OP_WRITE_REPORT, &op)) {
        return NULL;
    }
    HidBinding *b = ctx;
    if (!b->loaded) return hid_fail(env, "HID library not loaded");
    HidJob *j = calloc(1, sizeof(*j));
    if (!j) return hid_fail(env, "Out of memory");
    j->api = b->api;
    j->op = (HidOperation)op;
    if (!prepare(env, j, args)) {
        discard(env, j);
        return NULL;
    }
    if (j->op == HID_OP_CLOSE && j->device->users > 1) {
        if (uv_sem_init(&j->ready, 0)) {
            discard(env, j);
            return hid_fail(env, "Cannot schedule close");
        }
        j->interrupt = true;
    }
    napi_create_string_utf8(env, "ALLBlue HID I/O", NAPI_AUTO_LENGTH, &label);
    if (napi_create_promise(env, &j->promise, &promise) != napi_ok ||
        napi_create_async_work(env, NULL, label, execute, complete, j, &j->work) != napi_ok ||
        napi_queue_async_work(env, j->work) != napi_ok) {
        discard(env, j);
        return hid_fail(env, "Cannot schedule native HID I/O");
    }
    if (j->op == HID_OP_CLOSE) {
        j->device->closing = true;
        if (j->interrupt) {
            j->interrupt_started = uv_thread_create(&j->closer, interrupt_io, j) == 0;
            uv_sem_post(&j->ready);
        }
    }
    return promise;
}
