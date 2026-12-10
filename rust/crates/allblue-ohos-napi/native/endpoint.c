#include "sdk.h"
#include <string.h>

int64_t ab_get_number(Fields *f, const char *name, int64_t min, int64_t max, int64_t fallback) {
    napi_value value = ab_property(f->env, f->object, name);
    int64_t number = fallback;
    if (value && !ab_number(f->env, value, min, max, &number)) f->ok = false;
    return number;
}

bool ab_get_bool(Fields *f, const char *name, bool fallback) {
    napi_value value = ab_property(f->env, f->object, name);
    bool result = fallback;
    if (value && napi_get_value_bool(f->env, value, &result) != napi_ok) f->ok = false;
    return result;
}

const char *ab_get_text(Fields *f, const char *name, bool mandatory) {
    napi_value value = ab_property(f->env, f->object, name);
    if (!value) {
        if (mandatory) f->ok = false;
        return NULL;
    }
    if (f->strings->count == f->strings->capacity) {
        size_t capacity = f->strings->capacity ? f->strings->capacity * 2 : 16;
        char **next = realloc(f->strings->strings, capacity * sizeof(*next));
        if (next) {
            f->strings->strings = next;
            f->strings->capacity = capacity;
        } else {
            f->ok = false;
            return NULL;
        }
    }
    char *text = ab_copy_string(f->env, value, 64 * 1024);
    if (!text || (mandatory && !*text)) {
        free(text);
        f->ok = false;
        return NULL;
    }
    f->strings->strings[f->strings->count++] = text;
    return text;
}

void ab_free_strings(Strings *strings) {
    for (size_t i = 0; i < strings->count; i++) free(strings->strings[i]);
    free(strings->strings);
}

#define NUM(name, min, max, fallback) ab_get_number(f, name, min, max, fallback)
#define TEXT(name) ab_get_text(f, name, false)
#define REQUIRED(name) ab_get_text(f, name, true)
#define BOOL(name, fallback) ab_get_bool(f, name, fallback)
#define U32(name, fallback) ((uint32_t)NUM(name, 0, UINT32_MAX, fallback))
#define U16(name, fallback) ((uint16_t)NUM(name, 0, UINT16_MAX, fallback))

bool ab_network(Fields *f, allblue_network_binding_t *network) {
    network->interface_name = TEXT("interfaceName");
    network->interface_index = U32("interfaceIndex", 0);
    network->local_ip = TEXT("localIp");
    network->network_handle = (uint64_t)NUM("networkHandle", 0, ALLBLUE_NAPI_MAX_SAFE_NUMBER, 0);
    return f->ok;
}

bool ab_wifi(Fields *f, allblue_wifi_config_t *wifi) {
    *wifi = (allblue_wifi_config_t) {
        .struct_size = sizeof(*wifi), .ssid = REQUIRED("ssid"), .passphrase = TEXT("passphrase"),
        .match_prefix = BOOL("matchPrefix", false), .persistent = BOOL("persistent", false),
        .security = (int32_t)NUM("security", 0, INT32_MAX, 0), .timeout_ms = U32("timeoutMs", 0),
    };
    return f->ok;
}

static bool uuid_match(Fields *f, const char *name, allblue_ble_uuid_match_t *match, bool required) {
    napi_value value = ab_property(f->env, f->object, name);
    if (!value) return !required;
    Fields child = {true, f->env, value, f->strings};
    const char *kind = ab_get_text(&child, "kind", true);
    if (!kind) return false;
    if (strcmp(kind, "exact") == 0) match->kind = 0;
    else if (strcmp(kind, "prefix") == 0) match->kind = 1;
    else if (strcmp(kind, "pattern") == 0) match->kind = 2;
    else return false;
    match->value = ab_get_text(&child, "value", true);
    return child.ok;
}

static bool profile_candidates(Fields *f, Endpoint *endpoint) {
    napi_value array = ab_property(f->env, f->object, "profileCandidates"), value;
    if (!array) return true;
    uint32_t count;
    if (napi_get_array_length(f->env, array, &count) != napi_ok || count > 256) return false;
    if (!count) return true;
    endpoint->candidates = calloc(count, sizeof(*endpoint->candidates));
    if (!endpoint->candidates) return false;
    for (uint32_t i = 0; i < count; i++) {
        if (napi_get_element(f->env, array, i, &value) != napi_ok) return false;
        Fields child = {true, f->env, value, f->strings};
        allblue_ble_profile_candidate_t *candidate = &endpoint->candidates[i];
        if (!uuid_match(&child, "service", &candidate->service, true) ||
            !uuid_match(&child, "write", &candidate->write, true) ||
            !uuid_match(&child, "notify", &candidate->notify, false) ||
            !uuid_match(&child, "flow", &candidate->flow, false)) return false;
    }
    endpoint->opts.ble.profile_candidates = endpoint->candidates;
    endpoint->opts.ble.profile_candidate_count = count;
    return true;
}

bool ab_endpoint(Fields *f, Endpoint *e) {
    const int32_t kind = (int32_t)NUM("kind", 1, 6, 0);
    e->value = (allblue_endpoint_t){.struct_size = sizeof(e->value), .kind = kind};
    const napi_value bind = ab_property(f->env, f->object, "bind");
    const napi_value wifi = ab_property(f->env, f->object, "wifi");
    if (kind >= 5 && bind) {
        Fields nested = {true, f->env, bind, f->strings};
        if (!ab_network(&nested, &e->network)) f->ok = false;
    }
    if (kind >= 5 && wifi) {
        Fields nested = {true, f->env, wifi, f->strings};
        if (!ab_wifi(&nested, &e->wifi)) f->ok = false;
    }
    switch (kind) {
    case 1:
        e->opts.ble = (allblue_ble_open_opts_t) {
            .struct_size = sizeof(e->opts.ble), .device_id = REQUIRED("deviceId"),
            .profile = (int32_t)NUM("profile", 0, 1000, 0),
            .service_uuid = TEXT("serviceUuid"), .write_uuid = TEXT("writeUuid"),
            .notify_uuid = TEXT("notifyUuid"), .flow_uuid = TEXT("flowUuid"),
            .write_with_response = (int32_t)NUM("writeWithResponse", -1, 1, -1),
            .write_mode = (int32_t)NUM("writeMode", 0, 1000, 0),
            .override_chunk_size = U32("overrideChunkSize", U32("chunkSize", 0)), .ring_capacity = U32("ringCapacity", 0),
            .preferred_mtu = U16("preferredMtu", 0), .connect_timeout_ms = U32("connectTimeoutMs", 0),
            .ivt_fallback_on_credit_timeout = BOOL("ivtFallbackOnCreditTimeout", false),
            .write_stall_timeout_ms = U32("writeStallTimeoutMs", 0),
            .service_selection_order = U32("serviceSelectionOrder", 0),
            .inter_chunk_delay_ms = U32("interChunkDelayMs", 0),
        };
        if (!profile_candidates(f, e)) return false;
        e->value.options = &e->opts.ble;
        break;
    case 2:
        e->opts.classic = (allblue_classic_open_opts_t) {
            .struct_size = sizeof(e->opts.classic), .device_id = REQUIRED("deviceId"),
            .spp_uuid = TEXT("sppUuid"), .mfi_protocol = TEXT("mfiProtocol"), .secure = BOOL("secure", true),
            .rfcomm_channel = (uint8_t)NUM("rfcommChannel", 0, 30, 0),
            .connect_timeout_ms = U32("connectTimeoutMs", 0), .ring_capacity = U32("ringCapacity", 0),
            .overflow_policy = U32("overflowPolicy", 0),
        };
        e->value.options = &e->opts.classic;
        break;
    case 3:
        e->opts.usb = (allblue_usb_open_opts_t) {
            .struct_size = sizeof(e->opts.usb), .device_id = TEXT("deviceId"),
            .vid = U16("vid", 0), .pid = U16("pid", 0), .serial_number = TEXT("serialNumber"),
            .interface_number = (int32_t)NUM("interfaceNumber", -1, UINT8_MAX, -1),
            .in_endpoint = (int32_t)NUM("inEndpoint", -1, UINT8_MAX, -1),
            .out_endpoint = (int32_t)NUM("outEndpoint", -1, UINT8_MAX, -1),
            .android_fd = -1, .ring_capacity = U32("ringCapacity", 0),
            .open_timeout_ms = U32("openTimeoutMs", U32("connectTimeoutMs", 0)),
            .detach_kernel_driver = (int8_t)NUM("detachKernelDriver", -1, 1, 0),
            .backend = (int32_t)NUM("backend", 0, 3, 0),
            .configuration_value = (uint8_t)NUM("configurationValue", 0, UINT8_MAX, 0),
            .alternate_setting = (uint8_t)NUM("alternateSetting", 0, UINT8_MAX, 0),
            .has_configuration_value = ab_property(f->env, f->object, "configurationValue") != NULL,
            .has_alternate_setting = ab_property(f->env, f->object, "alternateSetting") != NULL,
            .zero_length_in_policy = U32("zeroLengthInPolicy", 0),
        };
        e->value.options = &e->opts.usb;
        break;
    case 4:
        e->opts.serial = (allblue_serial_open_opts_t) {
            .struct_size = sizeof(e->opts.serial), .path = TEXT("path"),
            .baud_rate = U32("baudRate", 115200), .data_bits = (uint8_t)NUM("dataBits", 5, 8, 8),
            .parity = (uint8_t)NUM("parity", 0, 2, 0), .stop_bits = (uint8_t)NUM("stopBits", 1, 2, 1),
            .flow_control = (uint8_t)NUM("flowControl", 0, 2, 0), .android_fd = -1,
            .vid = U16("vid", 0), .pid = U16("pid", 0), .ring_capacity = U32("ringCapacity", 0),
        };
        e->value.options = &e->opts.serial;
        break;
    case 5:
        e->opts.tcp = (allblue_tcp_endpoint_t) {
            .struct_size = sizeof(e->opts.tcp), .host = REQUIRED("host"), .port = U16("port", 0),
            .enable_nagle = BOOL("enableNagle", false), .disable_keepalive = BOOL("disableKeepalive", false),
            .keepalive_idle_secs = U32("keepaliveIdleSeconds", 0),
            .keepalive_interval_secs = U32("keepaliveIntervalSeconds", 0), .keepalive_retries = U32("keepaliveRetries", 0),
            .connect_timeout_ms = U32("connectTimeoutMs", 0), .recv_buffer_size = U32("recvBufferSize", 0),
            .send_buffer_size = U32("sendBufferSize", 0), .read_buffer_capacity = U32("ringCapacity", 0),
            .overflow_policy = U32("overflowPolicy", 0), .bind = bind ? &e->network : NULL,
            .wifi = wifi ? &e->wifi : NULL,
        };
        e->value.options = &e->opts.tcp;
        break;
    case 6:
        e->opts.udp = (allblue_udp_endpoint_t) {
            .struct_size = sizeof(e->opts.udp), .remote_host = TEXT("host"), .remote_port = U16("port", 0),
            .local_port = U16("localPort", 0), .max_datagram_size = U16("maxDatagramSize", 0),
            .broadcast = BOOL("broadcast", false), .multicast_group = TEXT("multicastGroup"),
            .bind = bind ? &e->network : NULL, .wifi = wifi ? &e->wifi : NULL,
        };
        e->value.options = &e->opts.udp;
        break;
    default:
        f->ok = false;
    }
    return f->ok;
}
