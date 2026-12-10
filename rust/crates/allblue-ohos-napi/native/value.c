#include "sdk.h"
#include <string.h>

static napi_value object(napi_env env) {
    napi_value value = NULL;
    return napi_create_object(env, &value) == napi_ok ? value : NULL;
}

static void field(napi_env env, napi_value value, const char *name, napi_value entry) {
    if (value && entry) napi_set_named_property(env, value, name, entry);
}

static void text(napi_env env, napi_value value, const char *name, const char *string) {
    if (string && *string) field(env, value, name, ab_text(env, string, strlen(string)));
}

#define B(name, flag) field(env, value, name, ab_bool(env, flag))
#define N(name, number) field(env, value, name, ab_int(env, (int64_t)(number)))
#define T(name, string) text(env, value, name, string)

napi_value ab_device(napi_env env, const allblue_device_t *device) {
    napi_value value = object(env);
    if (!value) return NULL;
    T("id", device->id);
    T("name", device->name);
    T("path", device->path);
    T("serialNumber", device->serial_number);
    N("transport", device->transport);
    N("rssi", device->rssi);
    B("connectable", device->connectable != 0);
    B("paired", device->paired != 0);
    N("vid", device->vid);
    N("pid", device->pid);
    if (device->interface_number >= 0) N("interfaceNumber", device->interface_number);
    if (device->manufacturer_data) {
        N("manufacturerCompanyId", device->manufacturer_company_id);
        field(env, value, "manufacturerData", ab_bytes(env, device->manufacturer_data, device->manufacturer_data_len));
    }
    napi_value services = NULL;
    if (device->service_uuids &&
        napi_create_array_with_length(env, device->service_uuids_len, &services) == napi_ok) {
        for (size_t i = 0; i < device->service_uuids_len; i++) {
            const char *uuid = device->service_uuids[i];
            if (uuid) napi_set_element(env, services, (uint32_t)i, ab_text(env, uuid, strlen(uuid)));
        }
        field(env, value, "serviceUuids", services);
    }
    return value;
}

napi_value ab_hid_device(napi_env env, const allblue_hid_info_t *device) {
    napi_value value = object(env);
    if (!value) return NULL;
    T("id", device->id);
    T("path", device->path);
    T("name", device->product);
    T("product", device->product);
    T("manufacturer", device->manufacturer);
    T("serialNumber", device->serial_number);
    N("vid", device->vid);
    N("pid", device->pid);
    N("releaseNumber", device->release_number);
    N("usagePage", device->usage_page);
    N("usage", device->usage);
    N("busType", device->bus_type);
    N("maxInputReportLength", device->max_input_report_len);
    N("maxOutputReportLength", device->max_output_report_len);
    N("maxFeatureReportLength", device->max_feature_report_len);
    return value;
}

napi_value ab_channel_snapshot(napi_env env, allblue_channel_t *channel) {
    napi_value value = object(env);
    if (!value) return NULL;
    N("state", allblue_channel_state(channel));
    N("maxPacketSize", allblue_channel_max_packet_size(channel));
    int32_t kind = ALLBLUE_DISCONNECT_NONE;
    if (allblue_channel_disconnect_reason(channel, &kind) == ALLBLUE_OK && kind != ALLBLUE_DISCONNECT_NONE) {
        N("disconnectKind", kind);
        const int status = allblue_channel_disconnect_diagnostic(channel);
        if (status) {
            N("status", status);
            T("message", allblue_last_error_message());
        }
    }
    return value;
}

napi_value ab_mtu(napi_env env, allblue_ble_mtu_t mtu) {
    napi_value value = object(env);
    N("attMtu", mtu.att_mtu);
    N("maxWritePayload", mtu.max_write_payload);
    N("peerLimit", mtu.peer_limit);
    N("effectivePayload", mtu.effective_payload);
    return value;
}

napi_value ab_packet(napi_env env, const allblue_packet_detail_t *packet) {
    napi_value value = object(env);
    N("kind", packet->kind);
    T("serviceUuid", packet->service_uuid);
    T("characteristicUuid", packet->characteristic_uuid);
    T("remoteIp", packet->remote_ip);
    T("source", packet->source);
    if (packet->remote_port) N("remotePort", packet->remote_port);
    field(env, value, "data", ab_bytes(env, packet->data, packet->length));
    return value;
}

napi_value ab_hid_report(napi_env env, int report_id, const uint8_t *bytes, size_t count) {
    napi_value value = object(env);
    N("reportId", report_id);
    field(env, value, "data", ab_bytes(env, bytes, count));
    return value;
}

napi_value ab_write_report(napi_env env, const allblue_write_report_t *report, const char *message) {
    napi_value value = object(env);
    N("outcome", report->outcome);
    N("confirmation", report->confirmation);
    N("status", report->status);
    N("confirmedBytes", report->confirmed_bytes);
    if (report->submitted_unknown_bytes != SIZE_MAX) N("submittedUnknownBytes", report->submitted_unknown_bytes);
    N("unsubmittedBytes", report->unsubmitted_bytes);
    B("observesSubmission", report->observes_submission != 0);
    T("message", message);
    return value;
}

napi_value ab_net_info(napi_env env, const allblue_net_info_t *info) {
    napi_value value = object(env);
    T("localIp", info->local_ip);
    T("remoteIp", info->remote_ip);
    N("localPort", info->local_port);
    N("remotePort", info->remote_port);
    N("localScopeId", info->local_scope_id);
    N("remoteScopeId", info->remote_scope_id);
    return value;
}

napi_value ab_wifi_info(napi_env env, const allblue_wifi_info_t *info, const allblue_wifi_radio_t *radio) {
    if (!info || !info->ssid) {
        napi_value empty = NULL;
        return napi_get_null(env, &empty) == napi_ok ? empty : NULL;
    }
    napi_value value = object(env);
    T("ssid", info->ssid);
    T("gatewayIp", info->gateway_ip);
    N("prefixLength", info->prefix_len);
    T("interfaceName", info->bind.interface_name);
    T("localIp", info->bind.local_ip);
    if (info->bind.interface_index) N("interfaceIndex", info->bind.interface_index);
    if (info->bind.network_handle) N("networkHandle", info->bind.network_handle);
    if (radio) {
        T("bssid", radio->bssid);
        N("frequencyMhz", radio->frequency_mhz);
        if (radio->has_rssi) N("rssi", radio->rssi_dbm);
    }
    return value;
}

napi_value ab_prepared_endpoint(napi_env env, const allblue_endpoint_t *endpoint) {
    if (!endpoint->options) return NULL;
    napi_value value = object(env);
    if (!value) return NULL;
    N("kind", endpoint->kind);
    switch (endpoint->kind) {
    case 1: {
        const allblue_ble_open_opts_t *ble = endpoint->options;
        T("deviceId", ble->device_id);
        T("serviceUuid", ble->service_uuid);
        T("notifyUuid", ble->notify_uuid);
        T("writeUuid", ble->write_uuid);
        T("flowUuid", ble->flow_uuid);
        N("profile", ble->profile);
        break;
    }
    case 2: {
        const allblue_classic_open_opts_t *classic = endpoint->options;
        T("deviceId", classic->device_id);
        T("sppUuid", classic->spp_uuid);
        T("mfiProtocol", classic->mfi_protocol);
        B("secure", classic->secure != 0);
        N("rfcommChannel", classic->rfcomm_channel);
        break;
    }
    case 3: {
        const allblue_usb_open_opts_t *usb = endpoint->options;
        T("deviceId", usb->device_id);
        T("serialNumber", usb->serial_number);
        N("vid", usb->vid);
        N("pid", usb->pid);
        N("interfaceNumber", usb->interface_number);
        N("inEndpoint", usb->in_endpoint);
        N("outEndpoint", usb->out_endpoint);
        if (usb->has_configuration_value) N("configurationValue", usb->configuration_value);
        if (usb->has_alternate_setting) N("alternateSetting", usb->alternate_setting);
        break;
    }
    case 4: {
        const allblue_serial_open_opts_t *serial = endpoint->options;
        T("path", serial->path);
        N("vid", serial->vid);
        N("pid", serial->pid);
        break;
    }
    case 5: {
        const allblue_tcp_endpoint_t *tcp = endpoint->options;
        T("host", tcp->host);
        N("port", tcp->port);
        break;
    }
    case 6: {
        const allblue_udp_endpoint_t *udp = endpoint->options;
        T("host", udp->remote_host);
        N("port", udp->remote_port);
        N("localPort", udp->local_port);
        break;
    }
    default: break;
    }
    return value;
}


napi_value ab_ble_profile(napi_env env, const allblue_ble_profile_info_t *profile) {
    napi_value value = object(env);
    T("serviceUuid", profile->service_uuid);
    T("writeUuid", profile->write_uuid);
    T("notifyUuid", profile->notify_uuid);
    T("flowUuid", profile->flow_uuid);
    N("writeWithResponse", profile->write_with_response);
    N("writeMode", profile->write_mode);
    return value;
}

napi_value ab_access(napi_env env, const allblue_access_result_t *access) {
    napi_value value = object(env);
    N("state", allblue_access_result_status(access));
    T("message", allblue_access_result_message(access));
    const allblue_endpoint_t *prepared = allblue_access_result_endpoint(access);
    if (prepared) field(env, value, "endpoint", ab_prepared_endpoint(env, prepared));
    return value;
}
