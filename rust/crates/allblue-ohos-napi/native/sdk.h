#ifndef ALLBLUE_OHOS_NAPI_SDK_H
#define ALLBLUE_OHOS_NAPI_SDK_H

#include "module.h"
#include <stdatomic.h>

typedef enum {
    RESOURCE_CHANNEL, RESOURCE_HID, RESOURCE_NETWORK, RESOURCE_OPEN_CONTROL, RESOURCE_HID_OPEN_CONTROL, RESOURCE_SUBSCRIPTION,
} ResourceKind;

int ab_start_blocking(napi_env env, napi_value label, void *job, napi_async_execute_callback execute,
    napi_async_complete_callback complete, bool close_job);

typedef struct Submission Submission;
Submission *ab_submission_create(napi_env env, napi_value callback);
void ab_submission_notify(void *data);
void ab_submission_settle(napi_env env, Submission *state);
void ab_submission_release(Submission *state);

typedef struct Registry Registry;
Registry *ab_registry(napi_env env);
void ab_registry_retain(Registry *registry);
void ab_registry_release(Registry *registry);
bool ab_registry_stopped(const Registry *registry);

typedef struct Resource {
    struct Resource *next;
    atomic_uint refs;
    uint32_t id;
    ResourceKind kind;
    void *raw;
    bool retiring;
    bool changing_flow;
    void *flow;
} Resource;

typedef struct {
    char **strings;
    size_t count, capacity;
} Strings;

typedef struct {
    allblue_endpoint_t value;
    allblue_network_binding_t network;
    allblue_wifi_config_t wifi;
    allblue_ble_profile_candidate_t *candidates;
    union {
        allblue_ble_open_opts_t ble;
        allblue_classic_open_opts_t classic;
        allblue_usb_open_opts_t usb;
        allblue_serial_open_opts_t serial;
        allblue_tcp_endpoint_t tcp;
        allblue_udp_endpoint_t udp;
    } opts;
} Endpoint;

typedef struct {
    bool ok;
    napi_env env;
    napi_value object;
    Strings *strings;
} Fields;

int64_t ab_get_number(Fields *fields, const char *name, int64_t min, int64_t max, int64_t fallback);
bool ab_get_bool(Fields *fields, const char *name, bool fallback);
const char *ab_get_text(Fields *fields, const char *name, bool mandatory);
void ab_free_strings(Strings *strings);
bool ab_endpoint(Fields *fields, Endpoint *endpoint);
bool ab_network(Fields *fields, allblue_network_binding_t *network);
bool ab_wifi(Fields *fields, allblue_wifi_config_t *wifi);
int ab_loopback(allblue_channel_t **out);
int ab_hid_loopback(allblue_hid_device_t **out);
napi_value ab_prepared_endpoint(napi_env env, const allblue_endpoint_t *endpoint);
napi_value ab_device(napi_env env, const allblue_device_t *device);
napi_value ab_hid_device(napi_env env, const allblue_hid_info_t *device);
napi_value ab_channel_snapshot(napi_env env, allblue_channel_t *channel);
napi_value ab_ble_profile(napi_env env, const allblue_ble_profile_info_t *profile);
napi_value ab_access(napi_env env, const allblue_access_result_t *access);
napi_value ab_mtu(napi_env env, allblue_ble_mtu_t mtu);
napi_value ab_packet(napi_env env, const allblue_packet_detail_t *packet);
napi_value ab_hid_report(napi_env env, int report_id, const uint8_t *bytes, size_t count);
napi_value ab_write_report(napi_env env, const allblue_write_report_t *report, const char *message);
napi_value ab_net_info(napi_env env, const allblue_net_info_t *info);
napi_value ab_wifi_info(napi_env env, const allblue_wifi_info_t *info, const allblue_wifi_radio_t *radio);
napi_value ab_snapshot_method(napi_env env, napi_callback_info info);
napi_value ab_cancel_writes_method(napi_env env, napi_callback_info info);
napi_value ab_cancel_open_method(napi_env env, napi_callback_info info);

Resource *ab_find_resource(napi_env env, napi_value value, ResourceKind kind, bool allow_retiring);
Resource *ab_resource_new(ResourceKind kind);
Resource *ab_retain_resource(Resource *resource);
void ab_resource_release(Resource *resource);
bool ab_attach_resource(napi_env env, Resource *resource);
void ab_detach_resource(napi_env env, Resource *resource);
bool ab_flow_create(napi_env env, napi_value value, allblue_custom_flow_t *flow, void **owner);
void ab_flow_release(void *owner);
int ab_subscription_start(void *subscription);
void ab_subscription_stop(void *subscription);
void *ab_subscription_create(napi_env env, napi_value operation, napi_value args, napi_value callback);
void ab_subscription_close(void *subscription);

typedef struct NetDiscovery NetDiscovery;
typedef struct NetRecord NetRecord;
typedef struct InterfaceRow InterfaceRow;
NetDiscovery *ab_net_discovery_parse(napi_env env, napi_value args, const allblue_open_control_t *control);
int ab_net_discovery_start(NetDiscovery *discovery, allblue_net_device_fn on_device,
    allblue_net_finished_fn on_finished, void *ctx, allblue_discoverer_t **out);
void ab_net_discovery_free(NetDiscovery *discovery);
NetRecord *ab_net_record_copy(const allblue_net_detail_t *detail);
void ab_net_record_free(NetRecord *record);
napi_value ab_net_record_value(napi_env env, const NetRecord *record);
napi_value ab_binding_value(napi_env env, const allblue_network_binding_t *binding);
int ab_net_interfaces(InterfaceRow **out);
void ab_net_interfaces_free(InterfaceRow *rows);
napi_value ab_net_interfaces_value(napi_env env, const InterfaceRow *rows);
int ab_subscription_accept_udp(void *subscription);

#endif
