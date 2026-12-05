#include "common.h"

int prepare_access(napi_env env, Job *job, napi_value request) {
    int64_t operation, transport;
    if (!number(env, property(env, request, "operation"), ALLBLUE_ACCESS_DISCOVER,
                ALLBLUE_ACCESS_LOCAL_NETWORK, &operation)) return 0;
    job->access_operation = (int32_t)operation;
    napi_value interactive = property(env, request, "interactive");
    if (!interactive || napi_get_value_bool(env, interactive, &job->interactive) != napi_ok) {
        fail(env, "Expected access interaction intent");
        return 0;
    }
    if (!prepare_open_control(env, job, request)) return 0;
    napi_value dialog = property(env, request, "pairingDialog");
    if (dialog && !retain_pairing_dialog(env, job, dialog)) return 0;
    if (operation == ALLBLUE_ACCESS_DISCOVER) {
        if (!number(env, property(env, request, "transport"), ALLBLUE_TRANSPORT_ALL,
                    ALLBLUE_TRANSPORT_NET, &transport)) return 0;
        job->mode = (int32_t)transport;
        return 1;
    }
    if (operation == ALLBLUE_ACCESS_LOCAL_NETWORK) return 1;
    napi_value target = property(env, request, "target");
    if (!target) {
        fail(env, "Expected access target");
        return 0;
    }
    return parse_endpoint(env, job, target);
}

static int targetless(int32_t operation) {
    return operation == ALLBLUE_ACCESS_DISCOVER || operation == ALLBLUE_ACCESS_LOCAL_NETWORK;
}

void execute_access(Job *job) {
    Api *api = &job->api;
    allblue_status_t (*evaluate)(const allblue_access_request_t *, allblue_access_result_t **) =
        job->interactive ? api->allblue_request_access : api->allblue_access_status;
    if (!evaluate || !api->allblue_access_result_status || !api->allblue_access_result_endpoint ||
            !api->allblue_access_result_free) {
        job->status = ALLBLUE_ERR_UNSUPPORTED;
        return;
    }
    allblue_endpoint_t target = job_endpoint(job);
    allblue_access_request_t request = {
        .struct_size = sizeof(request),
        .operation = job->access_operation,
        .transport = job->mode,
        .endpoint = targetless(job->access_operation) ? NULL : &target,
        .control = job->open_control,
    };
    job->status = job->pairing_dialog
        ? api->allblue_request_access_with_pairing_dialog(&request, job->pairing_dialog, &job->access_result)
        : evaluate(&request, &job->access_result);
}

napi_value access_value(napi_env env, Job *job) {
    if (!job->access_result) return NULL;
    int status = job->api.allblue_access_result_status(job->access_result);
    napi_value result;
    napi_create_object(env, &result);
    napi_set_named_property(env, result, "status", integer(env, status));
    if (job->api.allblue_access_result_message)
        set_text(env, result, "message", job->api.allblue_access_result_message(job->access_result));
    if (status != ALLBLUE_ACCESS_READY || targetless(job->access_operation)) return result;
    const allblue_endpoint_t *prepared = job->api.allblue_access_result_endpoint(job->access_result);
    if (!prepared || prepared->kind != job_endpoint(job).kind || !prepared->options) return NULL;
    napi_value target;
    napi_create_object(env, &target);
    switch (prepared->kind) {
    case ALLBLUE_TRANSPORT_BLE:
        set_text(env, target, "identity", ((const allblue_ble_open_opts_t *)prepared->options)->device_id);
        break;
    case ALLBLUE_TRANSPORT_CLASSIC: {
        const allblue_classic_open_opts_t *classic = prepared->options;
        set_text(env, target, "identity", classic->device_id);
        set_text(env, target, "protocol", classic->mfi_protocol);
        break;
    }
    case ALLBLUE_TRANSPORT_USB:
        set_text(env, target, "identity", ((const allblue_usb_open_opts_t *)prepared->options)->device_id);
        break;
    case ALLBLUE_TRANSPORT_SERIAL:
        set_text(env, target, "identity", ((const allblue_serial_open_opts_t *)prepared->options)->path);
        break;
    }
    napi_set_named_property(env, result, "target", target);
    return result;
}
