#include "sdk.h"
#include <stdio.h>
#include <string.h>

typedef enum {
    OPEN, DEVICES, READ, READ_EXACT, TRY_READ, WRITE, WRITE_REPORT, CLEAR, CLOSE,
    SET_FLOW, BLE_READ, BLE_WRITE, BLE_MTU, BLE_PROFILE, BLE_ADAPTER, NET_INFO, IS_DISCOVERING,
    ACCESS_STATUS, REQUEST_ACCESS, OPEN_CONTROL, CLOSE_CONTROL, NET_ACQUIRE, NET_RELEASE, WIFI_CURRENT,
    HID_DEVICES, HID_OPEN, HID_READ, HID_WRITE, HID_WRITE_REPORT, HID_FEATURE_SEND, HID_FEATURE_GET, HID_CLEAR, HID_CLOSE,
    SUB_OPEN, SUB_CLOSE, LOOPBACK, HID_IS_DISCOVERING, NET_INTERFACES, ACCEPT_UDP, UNSUPPORTED,
    HID_OPEN_CONTROL, HID_CLOSE_CONTROL, HID_LOOPBACK,
} Operation;

static const struct { const char *name; Operation op; } operations[] = {
    {"netInterfaces", NET_INTERFACES}, {"acceptUdp", ACCEPT_UDP}, {"openLoopback", LOOPBACK}, {"hidIsDiscovering", HID_IS_DISCOVERING},
    {"wifiScan", UNSUPPORTED}, {"wifiConnect", UNSUPPORTED}, {"wifiClose", UNSUPPORTED}, {"open", OPEN}, {"devices", DEVICES}, {"read", READ}, {"readExact", READ_EXACT}, {"tryRead", TRY_READ},
    {"write", WRITE}, {"writeReport", WRITE_REPORT}, {"clearReadBuffer", CLEAR}, {"close", CLOSE},
    {"setCustomFlow", SET_FLOW}, {"bleRead", BLE_READ}, {"bleWrite", BLE_WRITE}, {"bleMtu", BLE_MTU},
    {"bleProfile", BLE_PROFILE}, {"bleAdapterState", BLE_ADAPTER}, {"netInfo", NET_INFO},
    {"isDiscovering", IS_DISCOVERING}, {"accessStatus", ACCESS_STATUS}, {"requestAccess", REQUEST_ACCESS},
    {"createOpenControl", OPEN_CONTROL}, {"closeOpenControl", CLOSE_CONTROL},
    {"bindProcessNetwork", NET_ACQUIRE}, {"releaseProcessNetwork", NET_RELEASE}, {"wifiCurrent", WIFI_CURRENT},
    {"hidDevices", HID_DEVICES}, {"hidOpen", HID_OPEN}, {"hidRead", HID_READ}, {"hidWrite", HID_WRITE},
    {"hidWriteReport", HID_WRITE_REPORT}, {"hidSendFeature", HID_FEATURE_SEND}, {"hidGetFeature", HID_FEATURE_GET},
    {"hidClearReadBuffer", HID_CLEAR}, {"hidClose", HID_CLOSE}, {"hidOpenLoopback", HID_LOOPBACK},
    {"hidCreateOpenControl", HID_OPEN_CONTROL}, {"hidCloseOpenControl", HID_CLOSE_CONTROL},
};

typedef struct {
    Registry *registry;
    napi_async_work work;
    napi_deferred completion;
    Submission *submission;
    Operation op;
    Resource *target;
    Resource *token;
    Resource *output;
    int status;
    char diagnostic[512];
    uint8_t *buffer;
    size_t length, count;
    int64_t timeout;
    int32_t mode, response;
    uint8_t report_id;
    bool interactive;
    const char *id, *service, *characteristic;
    Strings strings;
    Endpoint endpoint;
    allblue_open_retry_t retry;
    allblue_access_request_t access;
    allblue_access_result_t *access_result;
    allblue_device_t *devices;
    allblue_hid_info_t *hid_devices;
    allblue_prepared_write_t *prepared;
    allblue_hid_prepared_write_t *hid_prepared;
    allblue_write_report_t report;
    allblue_hid_write_report_t hid_report;
    allblue_ble_mtu_t mtu;
    allblue_ble_profile_info_t profile;
    allblue_net_info_t net_info;
    allblue_wifi_info_t wifi;
    allblue_wifi_radio_t radio;
    InterfaceRow *interfaces;
    allblue_custom_flow_t flow;
    void *parser;
    char wifi_text[5][256];
} Job;

static void release_job(napi_env env, Job *job) {
    if (job->work && env) napi_delete_async_work(env, job->work);
    if (job->access_result) allblue_access_result_free(job->access_result);
    if (job->devices) allblue_devices_free(job->devices, job->count);
    if (job->hid_devices) allblue_hid_devices_free(job->hid_devices, job->count);
    if (job->prepared) allblue_prepared_write_free(job->prepared);
    if (job->hid_prepared) allblue_hid_prepared_write_free(job->hid_prepared);
    ab_submission_release(job->submission);
    ab_flow_release(job->parser);
    ab_resource_release(job->target);
    ab_resource_release(job->token);
    ab_resource_release(job->output);
    ab_registry_release(job->registry);
    ab_free_strings(&job->strings);
    free(job->endpoint.candidates);
    ab_net_interfaces_free(job->interfaces);
    free(job->buffer);
    free(job);
}

static bool allocate_buffer(Job *job) {
    job->buffer = malloc(job->length ? job->length : 1);
    return job->buffer != NULL;
}

static void copy_wifi(const allblue_wifi_info_t *wifi, void *context) {
    Job *job = context;
    job->wifi = *wifi;
    const allblue_wifi_radio_t *radio = allblue_wifi_info_radio(wifi);
    if (radio) job->radio = *radio;
    const char *input[] = {wifi->ssid, wifi->gateway_ip, wifi->bind.interface_name, wifi->bind.local_ip,
        radio ? radio->bssid : NULL};
    const char **output[] = {&job->wifi.ssid, &job->wifi.gateway_ip, &job->wifi.bind.interface_name,
        &job->wifi.bind.local_ip, &job->radio.bssid};
    for (size_t i = 0; i < sizeof(input) / sizeof(input[0]); i++) {
        if (input[i]) {
            snprintf(job->wifi_text[i], sizeof(job->wifi_text[i]), "%s", input[i]);
            *output[i] = job->wifi_text[i];
        }
    }
}

static void execute(napi_env env, void *data) {
    (void)env;
    Job *j = data;
    void *raw = j->target ? j->target->raw : NULL;
    const allblue_open_control_t *control = j->token ? j->token->raw : NULL;
    switch (j->op) {
    case LOOPBACK:
    case OPEN: {
        allblue_channel_t *channel = NULL;
        allblue_open_options_t options = {.struct_size = sizeof(options), .interactive = j->interactive, .control = control};
        j->status = j->op == LOOPBACK ? ab_loopback(&channel)
            : allblue_open_with_options(&j->endpoint.value, &options, &channel);
        j->output->raw = channel;
        break;
    }
    case DEVICES: j->status = allblue_devices(j->mode, NULL, NULL, &j->devices, &j->count); break;
    case READ: j->status = allblue_channel_read(raw, j->buffer, j->length, (uint32_t)j->timeout, &j->count); break;
    case READ_EXACT:
        j->status = allblue_channel_read_exact(raw, j->buffer, j->length, (uint32_t)j->timeout);
        j->count = j->length;
        break;
    case TRY_READ: j->status = allblue_channel_try_read(raw, j->buffer, j->length, &j->count); break;
    case WRITE:
    case WRITE_REPORT:
    case BLE_WRITE:
        j->report.struct_size = sizeof(j->report);
        if (j->op == BLE_WRITE) {
            j->status = allblue_ble_prepared_write_report(j->prepared, j->characteristic, j->response, j->mode,
                j->buffer, j->length, j->submission ? ab_submission_notify : NULL, j->submission, &j->report);
        } else {
            j->status = allblue_prepared_write_report(j->prepared, j->buffer, j->length, j->mode,
                j->submission ? ab_submission_notify : NULL, j->submission, &j->report);
        }
        if (!j->status && j->op == WRITE) j->status = j->report.status;
        break;
    case CLEAR: j->status = allblue_channel_clear_read_buffer(raw); break;
    case CLOSE: j->status = allblue_channel_close(raw); break;
    case SET_FLOW: j->status = allblue_channel_set_custom_flow(raw, j->parser ? &j->flow : NULL); break;
    case BLE_READ:
        j->status = allblue_ble_read_characteristic(raw, j->service, j->characteristic,
            j->buffer, j->length, (uint32_t)j->timeout, &j->count);
        break;
    case BLE_MTU: j->status = allblue_ble_mtu(raw, &j->mtu); break;
    case BLE_PROFILE: j->status = allblue_ble_profile_info(raw, &j->profile); break;
    case BLE_ADAPTER: j->status = allblue_ble_adapter_state(&j->response); break;
    case NET_INFO: j->status = allblue_channel_net_info(raw, &j->net_info); break;
    case IS_DISCOVERING: j->status = allblue_is_discovering(j->mode, &j->report_id); break;
    case ACCESS_STATUS:
    case REQUEST_ACCESS:
        j->access.control = control;
        j->status = j->op == ACCESS_STATUS ? allblue_access_status(&j->access, &j->access_result)
            : allblue_request_access(&j->access, &j->access_result);
        break;
    case OPEN_CONTROL: {
        allblue_open_control_t *token = NULL;
        j->status = allblue_open_control_new(&j->retry, &token);
        j->output->raw = token;
        break;
    }
    case CLOSE_CONTROL: allblue_open_control_cancel(raw); break;
    case HID_OPEN_CONTROL: {
        allblue_hid_open_control_t *token = NULL;
        const allblue_hid_open_retry_t retry = {.struct_size = sizeof(retry), .max_attempts = j->retry.max_attempts,
            .delay_ms = j->retry.delay_ms, .timeout_ms = j->retry.timeout_ms};
        j->status = allblue_hid_open_control_new(retry.timeout_ms ? &retry : NULL, &token);
        j->output->raw = token;
        break;
    }
    case HID_CLOSE_CONTROL: allblue_hid_open_control_cancel(raw); break;
    case NET_ACQUIRE: {
        allblue_process_network_lease_t *lease = NULL;
        j->status = j->endpoint.wifi.ssid
            ? allblue_process_network_acquire_wifi(&j->endpoint.wifi, j->interactive, &lease)
            : allblue_process_network_acquire(&j->endpoint.network, &lease);
        j->output->raw = lease;
        break;
    }
    case NET_RELEASE: j->status = allblue_process_network_release(raw); break;
    case WIFI_CURRENT: j->status = allblue_wifi_current(copy_wifi, j); break;
    case HID_DEVICES: j->status = allblue_hid_devices(NULL, NULL, &j->hid_devices, &j->count); break;
    case HID_OPEN: case HID_LOOPBACK: {
        allblue_hid_device_t *device = NULL;
        if (j->op == HID_LOOPBACK) j->status = ab_hid_loopback(&device);
        else if (j->token) j->status = allblue_hid_open_with_control(j->id, j->token->raw, &device);
        else j->status = allblue_hid_open(j->id, &device);
        j->output->raw = device;
        break;
    }
    case HID_READ:
        j->status = allblue_hid_read_input_report(raw, &j->report_id, j->buffer, j->length, j->timeout, &j->count);
        break;
    case HID_WRITE:
    case HID_WRITE_REPORT:
        j->hid_report.struct_size = sizeof(j->hid_report);
        j->status = allblue_hid_prepared_output_write_report(j->hid_prepared, j->report_id, j->buffer, j->length,
            j->submission ? ab_submission_notify : NULL, j->submission, &j->hid_report);
        if (!j->status && j->op == HID_WRITE) j->status = j->hid_report.status;
        break;
    case HID_FEATURE_SEND: j->status = allblue_hid_send_feature_report(raw, j->report_id, j->buffer, j->length); break;
    case HID_FEATURE_GET: j->status = allblue_hid_get_feature_report(raw, j->report_id, j->buffer, j->length, &j->count); break;
    case HID_CLEAR: j->status = allblue_hid_clear_read_buffer(raw); break;
    case HID_CLOSE: j->status = allblue_hid_close(raw); break;
    case SUB_OPEN: j->status = ab_subscription_start(j->output->raw); break;
    case SUB_CLOSE: ab_subscription_stop(raw); break;
    case NET_INTERFACES: j->status = ab_net_interfaces(&j->interfaces); break;
    case ACCEPT_UDP: j->status = ab_subscription_accept_udp(raw); break;
    case HID_IS_DISCOVERING: j->status = allblue_hid_is_discovering(&j->report_id); break;
    case UNSUPPORTED:
        j->status = ALLBLUE_ERR_UNSUPPORTED;
        snprintf(j->diagnostic, sizeof(j->diagnostic), "Wi-Fi hotspot control requires privileged HarmonyOS APIs");
        break;
    }
    if (!j->diagnostic[0] && (j->status || j->report.status || j->hid_report.status)) {
        const bool hid = (j->op >= HID_DEVICES && j->op <= HID_CLOSE) || j->op == HID_IS_DISCOVERING ||
            j->op == HID_OPEN_CONTROL || j->op == HID_CLOSE_CONTROL || j->op == HID_LOOPBACK;
        const char *message = hid ? allblue_hid_last_error_message() : allblue_last_error_message();
        snprintf(j->diagnostic, sizeof(j->diagnostic), "%s", message && *message ? message : "ALLBlue operation failed");
    }
}

static void put(napi_env env, napi_value object, const char *name, napi_value value) {
    if (object && value) napi_set_named_property(env, object, name, value);
}

static napi_value output(napi_env env, Job *j) {
    if (j->output) {
        napi_value result = (j->op == OPEN || j->op == LOOPBACK) ? ab_channel_snapshot(env, j->output->raw) : ab_int(env, j->output->id);
        if (j->op == OPEN || j->op == LOOPBACK) put(env, result, "handle", ab_int(env, j->output->id));
        if (!result || !ab_attach_resource(env, j->output)) return NULL;
        j->output = NULL;
        return result;
    }
    napi_value result = NULL;
    switch (j->op) {
    case DEVICES:
    case HID_DEVICES:
        if (napi_create_array_with_length(env, j->count, &result) != napi_ok) return NULL;
        for (size_t i = 0; i < j->count; i++) {
            napi_value item = j->op == DEVICES ? ab_device(env, &j->devices[i]) : ab_hid_device(env, &j->hid_devices[i]);
            if (!item || napi_set_element(env, result, (uint32_t)i, item) != napi_ok) return NULL;
        }
        return result;
    case READ: case READ_EXACT: case TRY_READ: case BLE_READ: case HID_FEATURE_GET:
        return ab_bytes(env, j->buffer, j->count);
    case WRITE: return ab_int(env, (int64_t)j->report.confirmed_bytes);
    case WRITE_REPORT: case BLE_WRITE: return ab_write_report(env, &j->report, j->diagnostic);
    case BLE_MTU: return ab_mtu(env, j->mtu);
    case BLE_PROFILE: return ab_ble_profile(env, &j->profile);
    case BLE_ADAPTER: return ab_int(env, j->response);
    case NET_INFO: return ab_net_info(env, &j->net_info);
    case NET_INTERFACES: return ab_net_interfaces_value(env, j->interfaces);
    case IS_DISCOVERING: case HID_IS_DISCOVERING: return ab_bool(env, j->report_id != 0);
    case ACCESS_STATUS: case REQUEST_ACCESS: return ab_access(env, j->access_result);
    case WIFI_CURRENT: return ab_wifi_info(env, &j->wifi, &j->radio);
    case HID_READ: return ab_hid_report(env, j->report_id, j->buffer, j->count);
    case HID_WRITE: return ab_int(env, (int64_t)j->hid_report.confirmed_bytes);
    case HID_WRITE_REPORT: {
        allblue_write_report_t report = {.outcome = j->hid_report.outcome, .confirmation = j->hid_report.confirmation,
            .status = j->hid_report.status, .confirmed_bytes = j->hid_report.confirmed_bytes,
            .submitted_unknown_bytes = j->hid_report.submitted_unknown_bytes,
            .unsubmitted_bytes = j->hid_report.unsubmitted_bytes, .observes_submission = j->hid_report.observes_submission};
        result = ab_write_report(env, &report, j->diagnostic);
        put(env, result, "reportId", ab_int(env, j->report_id));
        return result;
    }
    case CLOSE: return ab_channel_snapshot(env, j->target->raw);
    default: return ab_undefined(env);
    }
}

static bool retires(Operation op) {
    return op == CLOSE || op == HID_CLOSE || op == NET_RELEASE || op == CLOSE_CONTROL || op == HID_CLOSE_CONTROL || op == SUB_CLOSE;
}

static void complete(napi_env env, napi_status status, void *data) {
    Job *job = data;
    if (env && !ab_registry_stopped(job->registry)) {
        ab_submission_settle(env, job->submission);
        if (status == napi_ok && !job->status) {
            if (job->op == SET_FLOW) {
                ab_flow_release(job->target->flow);
                job->target->flow = job->parser;
                job->parser = NULL;
            } else if (job->op == OPEN && job->parser) {
                job->output->flow = job->parser;
                job->parser = NULL;
            }
            napi_value value = output(env, job);
            if (value) napi_resolve_deferred(env, job->completion, value);
            else napi_reject_deferred(env, job->completion, ab_error(env, ALLBLUE_ERR_INTERNAL, "Cannot marshal ALLBlue result"));
        } else {
            napi_value error = ab_error(env, job->status ? job->status : ALLBLUE_ERR_CANCELLED,
                job->diagnostic[0] ? job->diagnostic : "ALLBlue job cancelled");
            if (error) napi_reject_deferred(env, job->completion, error);
        }
        if (retires(job->op) && status == napi_ok && !job->status) ab_detach_resource(env, job->target);
        else if (job->target && retires(job->op)) job->target->retiring = false;
        if (job->op == SET_FLOW) job->target->changing_flow = false;
    }
    release_job(env, job);
}

static bool new_target(Job *job, ResourceKind kind) {
    job->output = ab_resource_new(kind);
    return job->output != NULL;
}

static int prepare_job(napi_env env, Job *j, napi_value args) {
    Fields fields = {true, env, args, &j->strings};
    napi_value handle = ab_property(env, args, "handle");
    int status = ALLBLUE_OK;
    j->timeout = ab_get_number(&fields, "timeoutMs", j->op == HID_READ ? -1 : 0, UINT32_MAX, 5000);
    j->mode = (int32_t)ab_get_number(&fields, "transport", 0, ALLBLUE_TRANSPORT_NET, ALLBLUE_TRANSPORT_ALL);
    j->interactive = ab_get_bool(&fields, "interactive", false);
    napi_value token = ab_property(env, args, "openControl");
    if (token) {
        const ResourceKind kind = j->op == HID_OPEN ? RESOURCE_HID_OPEN_CONTROL : RESOURCE_OPEN_CONTROL;
        j->token = ab_retain_resource(ab_find_resource(env, token, kind, false));
        if (!j->token) return ALLBLUE_ERR_INVALID_ARG;
    }
    switch (j->op) {
    case OPEN:
        if (!new_target(j, RESOURCE_CHANNEL)) return ALLBLUE_ERR_INTERNAL;
        /* fall through */
    case ACCESS_STATUS: case REQUEST_ACCESS: {
        napi_value endpoint = ab_property(env, args, "endpoint");
        if (endpoint) {
            Fields ep = {true, env, endpoint, &j->strings};
            if (!ab_endpoint(&ep, &j->endpoint)) return ALLBLUE_ERR_INVALID_ARG;
        } else if (j->op == OPEN) {
            return ALLBLUE_ERR_INVALID_ARG;
        }
        if (j->op == OPEN && j->endpoint.value.kind == 1) {
            napi_value flow = ab_property(env, endpoint, "customFlow");
            if (flow && !ab_flow_create(env, flow, &j->flow, &j->parser)) return ALLBLUE_ERR_INVALID_ARG;
            if (j->parser) j->endpoint.opts.ble.custom_flow = &j->flow;
        }
        j->access = (allblue_access_request_t){.struct_size = sizeof(j->access),
            .operation = (int32_t)ab_get_number(&fields, "accessOperation", 1, 5, 1),
            .transport = j->mode, .endpoint = endpoint ? &j->endpoint.value : NULL};
        break;
    }
    case OPEN_CONTROL: case HID_OPEN_CONTROL:
        if (!new_target(j, j->op == OPEN_CONTROL ? RESOURCE_OPEN_CONTROL : RESOURCE_HID_OPEN_CONTROL)) {
            return ALLBLUE_ERR_INTERNAL;
        }
        j->retry = (allblue_open_retry_t){ .struct_size = sizeof(j->retry),
            .max_attempts = (uint32_t)ab_get_number(&fields, "maxAttempts", 1, UINT32_MAX, 1),
            .delay_ms = (uint32_t)ab_get_number(&fields, "delayMs", 0, UINT32_MAX, 0),
            .timeout_ms = (uint32_t)ab_get_number(&fields, "timeoutMs", 0, UINT32_MAX, 0),
        };
        break;
    case NET_ACQUIRE: {
        if (!new_target(j, RESOURCE_NETWORK)) return ALLBLUE_ERR_INTERNAL;
        napi_value wifi = ab_property(env, args, "wifi"), bind = ab_property(env, args, "bind");
        if (!wifi && !bind) return ALLBLUE_ERR_INVALID_ARG;
        Fields nested = {true, env, wifi ? wifi : bind, &j->strings};
        if (!(wifi ? ab_wifi(&nested, &j->endpoint.wifi) : ab_network(&nested, &j->endpoint.network))) {
            return ALLBLUE_ERR_INVALID_ARG;
        }
        break;
    }
    case HID_OPEN:
        if (!new_target(j, RESOURCE_HID)) return ALLBLUE_ERR_INTERNAL;
        j->id = ab_get_text(&fields, "id", true);
        break;
    case LOOPBACK: if (!new_target(j, RESOURCE_CHANNEL)) return ALLBLUE_ERR_INTERNAL; break;
    case HID_LOOPBACK: if (!new_target(j, RESOURCE_HID)) return ALLBLUE_ERR_INTERNAL; break;
    case UNSUPPORTED: case HID_IS_DISCOVERING: case NET_INTERFACES:
    case DEVICES: case HID_DEVICES: case IS_DISCOVERING: case WIFI_CURRENT: case BLE_ADAPTER: break;
    default: {
        ResourceKind kind = j->op >= HID_READ ? RESOURCE_HID : RESOURCE_CHANNEL;
        if (j->op == NET_RELEASE) kind = RESOURCE_NETWORK;
        if (j->op == CLOSE_CONTROL) kind = RESOURCE_OPEN_CONTROL;
        if (j->op == HID_CLOSE_CONTROL) kind = RESOURCE_HID_OPEN_CONTROL;
        if (j->op == ACCEPT_UDP) kind = RESOURCE_SUBSCRIPTION;
        j->target = ab_retain_resource(ab_find_resource(env, handle, kind, false));
        if (!j->target) return ALLBLUE_ERR_DISCONNECTED;
        break;
    }
    }
    switch (j->op) {
    case WRITE: case WRITE_REPORT: case BLE_WRITE: case HID_WRITE: case HID_WRITE_REPORT: case HID_FEATURE_SEND: {
        const uint8_t *bytes;
        if (!ab_view(env, ab_property(env, args, "data"), &bytes, &j->length)) return ALLBLUE_ERR_INVALID_ARG;
        if (!allocate_buffer(j)) return ALLBLUE_ERR_INTERNAL;
        if (j->length) memcpy(j->buffer, bytes, j->length);
        j->mode = (int32_t)ab_get_number(&fields, "writeMode", 0, 1000, 0);
        j->response = (int32_t)ab_get_number(&fields, "withResponse", -1, 1, -1);
        j->report_id = (uint8_t)ab_get_number(&fields, "reportId", 0, UINT8_MAX, 0);
        if (j->op == BLE_WRITE) j->characteristic = ab_get_text(&fields, "characteristicUuid", true);
        if (j->op == HID_WRITE || j->op == HID_WRITE_REPORT) {
            status = allblue_hid_prepare_output_write(j->target->raw, &j->hid_prepared);
        } else if (j->op != HID_FEATURE_SEND) {
            status = allblue_channel_prepare_write(j->target->raw, &j->prepared);
        }
        napi_value callback = ab_property(env, args, "onSubmitted");
        if (callback && !status && !(j->submission = ab_submission_create(env, callback))) {
            return ALLBLUE_ERR_INVALID_ARG;
        }
        break;
    }
    case BLE_READ:
        j->characteristic = ab_get_text(&fields, "characteristicUuid", true);
        j->service = ab_get_text(&fields, "serviceUuid", false);
        /* fall through */
    case READ: case TRY_READ: case READ_EXACT: case HID_READ: case HID_FEATURE_GET:
        j->length = (size_t)ab_get_number(&fields, "length", 0, ALLBLUE_NAPI_MAX_COPY, 4096);
        j->report_id = (uint8_t)ab_get_number(&fields, "reportId", 0, UINT8_MAX, 0);
        if (!allocate_buffer(j)) return ALLBLUE_ERR_INTERNAL;
        break;
    case SET_FLOW: {
        if (j->target->changing_flow) return ALLBLUE_ERR_BUSY;
        napi_value flow = ab_property(env, args, "flow");
        napi_valuetype type = napi_undefined;
        if (flow && napi_typeof(env, flow, &type) != napi_ok) return ALLBLUE_ERR_INVALID_ARG;
        if (flow && type != napi_null && !ab_flow_create(env, flow, &j->flow, &j->parser)) return ALLBLUE_ERR_INVALID_ARG;
        break;
    }
    default: break;
    }
    return fields.ok ? status : ALLBLUE_ERR_INVALID_ARG;
}

static napi_value schedule(napi_env env, Job *job, const char *name) {
    napi_value label = ab_text(env, name, NAPI_AUTO_LENGTH);
    napi_value promise = NULL;
    const bool closing = retires(job->op);
    if (job->target && closing) job->target->retiring = true;
    if (job->op == SET_FLOW) job->target->changing_flow = true;
    int status = ALLBLUE_ERR_INTERNAL;
    if (label && napi_create_promise(env, &job->completion, &promise) == napi_ok) {
        switch (job->op) {
        case OPEN: case HID_OPEN: case READ: case READ_EXACT: case BLE_READ: case HID_READ:
        case WRITE: case WRITE_REPORT: case BLE_WRITE: case HID_WRITE: case HID_WRITE_REPORT:
        case REQUEST_ACCESS: case NET_ACQUIRE: case SUB_OPEN:
        case CLOSE: case HID_CLOSE: case NET_RELEASE: case CLOSE_CONTROL: case HID_CLOSE_CONTROL: case SUB_CLOSE:
            // These operations can wait for an external event. Work running
            // in the N-API worker pool can delay environment cleanup.
            status = ab_start_blocking(env, label, job, execute, complete, closing);
            if (!status) return promise;
            break;
        default:
            if (napi_create_async_work(env, NULL, label, execute, complete, job, &job->work) == napi_ok &&
                napi_queue_async_work(env, job->work) == napi_ok) return promise;
            break;
        }
    }
    if (job->target && closing) job->target->retiring = false;
    if (job->op == SET_FLOW) job->target->changing_flow = false;
    if (promise) {
        napi_value error = ab_error(env, status, "Cannot schedule ALLBlue operation");
        if (error) napi_reject_deferred(env, job->completion, error);
    }
    release_job(env, job);
    return promise ? promise : ab_throw(env, status, "Cannot schedule ALLBlue operation");
}

static Job *new_job(napi_env env, Operation op) {
    Job *job = calloc(1, sizeof(*job));
    if (!job) return NULL;
    job->op = op;
    job->registry = ab_registry(env);
    if (!job->registry) {
        free(job);
        return NULL;
    }
    ab_registry_retain(job->registry);
    return job;
}

napi_value allblue_napi_invoke(napi_env env, napi_callback_info info) {
    napi_value args[2];
    if (!ab_get_args(env, info, 2, args)) return NULL;
    char *name = ab_copy_string(env, args[0], 64);
    if (!name) return ab_throw(env, ALLBLUE_ERR_INVALID_ARG, "Expected an ALLBlue operation name");
    size_t index = 0;
    for (; index < sizeof(operations) / sizeof(operations[0]); index++) {
        if (!strcmp(operations[index].name, name)) break;
    }
    free(name);
    if (index == sizeof(operations) / sizeof(operations[0])) {
        return ab_throw(env, ALLBLUE_ERR_UNSUPPORTED, "Unknown ALLBlue operation");
    }
    napi_valuetype type;
    if (napi_typeof(env, args[1], &type) != napi_ok || type != napi_object) {
        return ab_throw(env, ALLBLUE_ERR_INVALID_ARG, "Expected ALLBlue operation arguments");
    }
    Job *job = new_job(env, operations[index].op);
    if (!job) return ab_throw(env, ALLBLUE_ERR_INTERNAL, "Cannot allocate ALLBlue job");
    int status = prepare_job(env, job, args[1]);
    if (status) {
        release_job(env, job);
        return ab_throw(env, status, "Invalid ALLBlue arguments or unavailable handle");
    }
    return schedule(env, job, operations[index].name);
}

napi_value allblue_napi_subscribe(napi_env env, napi_callback_info info) {
    napi_value args[3];
    if (!ab_get_args(env, info, 3, args)) return NULL;
    napi_valuetype type;
    if (napi_typeof(env, args[2], &type) != napi_ok || type != napi_function) {
        return ab_throw(env, ALLBLUE_ERR_INVALID_ARG, "Expected an ALLBlue event callback");
    }
    char *operation = ab_copy_string(env, args[0], 64);
    if (!operation) return ab_throw(env, ALLBLUE_ERR_INVALID_ARG, "Expected an ALLBlue subscription operation");
    const bool hotspot = strcmp(operation, "watchWifiState") == 0;
    free(operation);
    if (hotspot) return ab_throw(env, ALLBLUE_ERR_UNSUPPORTED, "Wi-Fi hotspot sessions require privileged HarmonyOS APIs");
    Job *job = new_job(env, SUB_OPEN);
    if (!job) return ab_throw(env, ALLBLUE_ERR_INTERNAL, "Cannot allocate ALLBlue subscription");
    job->output = ab_resource_new(RESOURCE_SUBSCRIPTION);
    if (!job->output || !(job->output->raw = ab_subscription_create(env, args[0], args[1], args[2]))) {
        release_job(env, job);
        return ab_throw(env, ALLBLUE_ERR_INVALID_ARG, "Invalid ALLBlue subscription arguments");
    }
    return schedule(env, job, "ALLBlue subscribe");
}

napi_value allblue_napi_unsubscribe(napi_env env, napi_callback_info info) {
    napi_value args[1];
    if (!ab_get_args(env, info, 1, args)) return NULL;
    Job *job = new_job(env, SUB_CLOSE);
    if (!job) return ab_throw(env, ALLBLUE_ERR_INTERNAL, "Cannot allocate ALLBlue unsubscribe");
    job->target = ab_retain_resource(ab_find_resource(env, args[0], RESOURCE_SUBSCRIPTION, false));
    if (!job->target) {
        release_job(env, job);
        return ab_throw(env, ALLBLUE_ERR_DISCONNECTED, "ALLBlue subscription is closed");
    }
    return schedule(env, job, "ALLBlue unsubscribe");
}

napi_value ab_snapshot_method(napi_env env, napi_callback_info info) {
    napi_value args[1];
    if (!ab_get_args(env, info, 1, args)) return NULL;
    Resource *r = ab_find_resource(env, args[0], RESOURCE_CHANNEL, true);
    if (!r) return ab_throw(env, ALLBLUE_ERR_DISCONNECTED, "ALLBlue channel is closed");
    return ab_channel_snapshot(env, r->raw);
}

napi_value ab_cancel_writes_method(napi_env env, napi_callback_info info) {
    napi_value args[1];
    if (!ab_get_args(env, info, 1, args)) return NULL;
    Resource *r = ab_find_resource(env, args[0], RESOURCE_CHANNEL, true);
    int status;
    if (r) status = allblue_channel_cancel_writes(r->raw);
    else {
        r = ab_find_resource(env, args[0], RESOURCE_HID, true);
        status = r ? allblue_hid_cancel_writes(r->raw) : ALLBLUE_ERR_DISCONNECTED;
    }
    return status ? ab_throw(env, status, "ALLBlue device is closed") : ab_undefined(env);
}

napi_value ab_cancel_open_method(napi_env env, napi_callback_info info) {
    napi_value args[1];
    if (!ab_get_args(env, info, 1, args)) return NULL;
    Resource *r = ab_find_resource(env, args[0], RESOURCE_OPEN_CONTROL, true);
    if (r) allblue_open_control_cancel(r->raw);
    else {
        r = ab_find_resource(env, args[0], RESOURCE_HID_OPEN_CONTROL, true);
        if (!r) return ab_throw(env, ALLBLUE_ERR_INVALID_ARG, "Unknown ALLBlue open control");
        allblue_hid_open_control_cancel(r->raw);
    }
    return ab_undefined(env);
}
