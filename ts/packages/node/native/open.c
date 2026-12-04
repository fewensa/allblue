#include "common.h"

int parse_endpoint(napi_env env, Job *j, napi_value obj) {
    int64_t value;
    size_t strings = 0;
    if (!number(env, property(env, obj, "transport"), 1, 5, &value)) return 0;
    j->mode = (int32_t)value;
    if (j->mode == ALLBLUE_TRANSPORT_NET) return parse_net(env, j, obj);
#define FIELD(member, key, low, high, fallback) do { \
    napi_value v = property(env, obj, key); value = fallback; \
    if (v && !number(env, v, low, high, &value)) return 0; \
    j->endpoint.member = value; \
} while (0)
#define STRING(member, key) do { \
    napi_value v = property(env, obj, key); \
    if (v) { \
        char *s = string_copy(env, v); \
        if (!s) { fail(env, "Invalid " key); return 0; } \
        j->endpoint.member = j->strings[strings++] = s; \
    } \
} while (0)
    switch (j->mode) {
    case ALLBLUE_TRANSPORT_BLE:
        j->endpoint.ble.struct_size = sizeof(j->endpoint.ble);
        STRING(ble.device_id, "deviceId");
        STRING(ble.service_uuid, "serviceUuid");
        STRING(ble.write_uuid, "writeUuid");
        STRING(ble.notify_uuid, "notifyUuid");
        STRING(ble.flow_uuid, "flowUuid");
        FIELD(ble.preferred_mtu, "preferredMtu", 0, UINT16_MAX, 0);
        FIELD(ble.ivt_fallback_on_credit_timeout, "ivtFallbackOnCreditTimeout", 0, 1, 0);
        FIELD(ble.write_stall_timeout_ms, "writeStallTimeoutMs", 0, UINT32_MAX, 0);
        FIELD(ble.inter_chunk_delay_ms, "interChunkDelayMs", 0, UINT32_MAX, 0);
        if (!parse_ble_candidates(env, j, obj)) return 0;
        FIELD(ble.profile, "profile", 0, 1000, 0);
        FIELD(ble.write_with_response, "writeWithResponse", -1, INT32_MAX, -1);
        FIELD(ble.service_selection_order, "serviceSelectionOrder", 0, 1, 0);
        FIELD(ble.write_mode, "writeMode", 0, 1000, 0);
        FIELD(ble.override_chunk_size, "overrideChunkSize", 0, UINT32_MAX, 0);
        FIELD(ble.ring_capacity, "ringCapacity", 0, UINT32_MAX, 0);
        FIELD(ble.connect_timeout_ms, "connectTimeoutMs", 0, UINT32_MAX, 0);
        if ((j->endpoint.ble.inter_chunk_delay_ms || j->endpoint.ble.profile_candidate_count) &&
            !j->api.allblue_ble_profile_info) {
            napi_throw(env, js_error(env, ALLBLUE_ERR_UNSUPPORTED, "Native library lacks BLE profile selection and pacing"));
            return 0;
        }
        if (property(env, obj, "customFlow")) {
            if (!parse_flow(env, j, property(env, obj, "customFlow"))) return 0;
            j->endpoint.ble.custom_flow = &j->flow;
        }
        break;
    case ALLBLUE_TRANSPORT_CLASSIC:
        j->endpoint.classic.struct_size = sizeof(j->endpoint.classic);
        STRING(classic.device_id, "deviceId");
        FIELD(classic.overflow_policy, "overflowPolicy", 0, 3, 0);
        FIELD(classic.rfcomm_channel, "rfcommChannel", 0, 30, 0);
        STRING(classic.spp_uuid, "sppUuid");
        STRING(classic.mfi_protocol, "mfiProtocol");
        FIELD(classic.secure, "secure", 0, 1, 1);
        FIELD(classic.connect_timeout_ms, "connectTimeoutMs", 0, UINT32_MAX, 0);
        FIELD(classic.ring_capacity, "ringCapacity", 0, UINT32_MAX, 0);
        break;
    case ALLBLUE_TRANSPORT_USB:
        j->endpoint.usb.struct_size = sizeof(j->endpoint.usb);
        FIELD(usb.vid, "vid", 0, UINT16_MAX, 0);
        FIELD(usb.pid, "pid", 0, UINT16_MAX, 0);
        STRING(usb.device_id, "deviceId");
        j->endpoint.usb.has_configuration_value = property(env, obj, "configurationValue") != NULL;
        j->endpoint.usb.has_alternate_setting = property(env, obj, "alternateSetting") != NULL;
        FIELD(usb.configuration_value, "configurationValue", 0, UINT8_MAX, 0);
        FIELD(usb.alternate_setting, "alternateSetting", 0, UINT8_MAX, 0);
        FIELD(usb.zero_length_in_policy, "zeroLengthInPolicy", 0, 2, 0);
        FIELD(usb.detach_kernel_driver, "detachKernelDriver", -1, 1, 0);
        STRING(usb.serial_number, "serialNumber");
        FIELD(usb.interface_number, "interfaceNumber", -1, INT32_MAX, -1);
        FIELD(usb.in_endpoint, "inEndpoint", -1, INT32_MAX, -1);
        FIELD(usb.out_endpoint, "outEndpoint", -1, INT32_MAX, -1);
        FIELD(usb.backend, "backend", 0, 3, 0);
        FIELD(usb.android_fd, "androidFd", -1, INT32_MAX, -1);
        FIELD(usb.open_timeout_ms, "openTimeoutMs", 0, UINT32_MAX, 0);
        FIELD(usb.ring_capacity, "ringCapacity", 0, UINT32_MAX, 0);
        break;
    case ALLBLUE_TRANSPORT_SERIAL:
        j->endpoint.serial.struct_size = sizeof(j->endpoint.serial);
        STRING(serial.path, "path");
        FIELD(serial.baud_rate, "baudRate", 0, UINT32_MAX, 0);
        FIELD(serial.data_bits, "dataBits", 0, UINT8_MAX, 0);
        FIELD(serial.parity, "parity", 0, 2, 0);
        FIELD(serial.stop_bits, "stopBits", 0, 2, 0);
        FIELD(serial.flow_control, "flowControl", 0, 2, 0);
        FIELD(serial.android_fd, "androidFd", -1, INT32_MAX, -1);
        FIELD(serial.vid, "vid", 0, UINT16_MAX, 0);
        FIELD(serial.pid, "pid", 0, UINT16_MAX, 0);
        FIELD(serial.ring_capacity, "ringCapacity", 0, UINT32_MAX, 0);
        break;
    }
    bool pending;
    napi_is_exception_pending(env, &pending);
    return !pending;
}

typedef struct {
    Api api;
    allblue_custom_sink_t *sink;
} Loopback;
static void bind_sink(void *ctx, allblue_custom_sink_t *sink) {
    Loopback *l = ctx;
    l->sink = sink;
    const uint8_t credits[] = {1, 64};
    l->api.allblue_custom_sink_push_flow_control(sink, credits, sizeof(credits));
}
static size_t mtu(void *ctx) { (void)ctx; return 64; }
static uint8_t ready(void *ctx) { (void)ctx; return 1; }
static allblue_status_t echo(void *ctx, const uint8_t *p, size_t n, size_t *sent) {
    Loopback *l = ctx;
    l->api.allblue_custom_sink_push_data(l->sink, p, n);
    const uint8_t credit[] = {1, 1};
    l->api.allblue_custom_sink_push_flow_control(l->sink, credit, sizeof(credit));
    *sent = n;
    return ALLBLUE_OK;
}
static void destroy(void *ctx) {
    Loopback *l = ctx;
    l->api.allblue_custom_sink_free(l->sink);
    free(l);
}
int open_channel(Job *j) {
    allblue_channel_t **out = &j->channel->raw;
    if (j->op == LOOPBACK) {
        Loopback *l = calloc(1, sizeof(*l));
        if (!l) return ALLBLUE_ERR_INTERNAL;
        l->api = j->api;
        allblue_custom_driver_vtable_t table = {
            sizeof(table), l, bind_sink, mtu, ready, echo, NULL, destroy
        };
        return j->api.allblue_open_custom(&table, 1024 * 1024, ALLBLUE_WRITE_CHUNKED, out);
    }
    if (j->open_control) return open_controlled_channel(j);
    switch (j->mode) {
    case ALLBLUE_TRANSPORT_BLE: return j->api.allblue_open_ble(&j->endpoint.ble, out);
    case ALLBLUE_TRANSPORT_CLASSIC: return j->api.allblue_open_classic(&j->endpoint.classic, out);
    case ALLBLUE_TRANSPORT_USB: return j->api.allblue_open_usb(&j->endpoint.usb, out);
    case ALLBLUE_TRANSPORT_NET: return j->udp ? j->api.allblue_open_udp(&j->endpoint.udp, out)
                                              : j->api.allblue_open_tcp(&j->endpoint.tcp, out);
    default: return j->api.allblue_open_serial(&j->endpoint.serial, out);
    }
}
