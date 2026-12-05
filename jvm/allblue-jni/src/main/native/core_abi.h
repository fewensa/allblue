#ifndef CORE_ABI_H
#define CORE_ABI_H

#include <allblue/allblue.h>

typedef struct {
    allblue_status_t (*discover_watcher_open_with_access)(int32_t, size_t, uint8_t,
            const allblue_open_control_t *, allblue_doorbell_fn, void *, allblue_discover_watcher_t **);
    int32_t (*request_access_with_pairing_dialog)(const allblue_access_request_t *,
            const allblue_pairing_dialog_t *, allblue_access_result_t **);
    int32_t (*pairing_dialog_new)(uint32_t, allblue_pairing_dialog_t **);
    int32_t (*pairing_dialog_take)(const allblue_pairing_dialog_t *, allblue_pairing_prompt_t **);
    int32_t (*pairing_dialog_reply)(const allblue_pairing_dialog_t *, uint64_t, int32_t, const char *);
    void (*pairing_prompt_free)(allblue_pairing_prompt_t *);
    void (*pairing_dialog_cancel)(const allblue_pairing_dialog_t *);
    void (*pairing_dialog_free)(allblue_pairing_dialog_t *);
    allblue_status_t (*request_access)(const allblue_access_request_t *, allblue_access_result_t **);
    allblue_status_t (*access_status)(const allblue_access_request_t *, allblue_access_result_t **);
    int32_t (*access_result_status)(const allblue_access_result_t *);
    const allblue_endpoint_t *(*access_result_endpoint)(const allblue_access_result_t *);
    void (*access_result_free)(allblue_access_result_t *);
    allblue_status_t (*open_with_options)(const allblue_endpoint_t *, const allblue_open_options_t *, allblue_channel_t **);
    allblue_status_t (*open_control_new)(const allblue_open_retry_t *, allblue_open_control_t **);
    allblue_status_t (*open_control_remaining)(const allblue_open_control_t *, uint32_t *);
    void (*open_control_cancel)(const allblue_open_control_t *);
    void (*open_control_free)(allblue_open_control_t *);
    uint32_t (*abi_version)(void);
    uint32_t (*supported_transports)(void);
    const char *(*access_result_message)(const allblue_access_result_t *);
    const char * (*last_error_message)(void);
    allblue_status_t (*channel_set_custom_flow)(allblue_channel_t *ch, const struct allblue_custom_flow_t *flow);
    allblue_status_t (*channel_write)(allblue_channel_t *ch, const uint8_t *data, size_t len, int32_t write_mode);
    allblue_status_t (*channel_write_report_v2)(allblue_channel_t *, const uint8_t *, size_t, int32_t,
                                                allblue_write_submitted_fn, void *, allblue_write_report_t *);
    allblue_status_t (*channel_prepare_write)(const allblue_channel_t *, allblue_prepared_write_t **);
    allblue_status_t (*prepared_write_report)(const allblue_prepared_write_t *, const uint8_t *, size_t, int32_t,
                                               allblue_write_submitted_fn, void *, allblue_write_report_t *);
    void (*prepared_write_free)(allblue_prepared_write_t *);
    allblue_status_t (*channel_cancel_writes)(allblue_channel_t *);
    allblue_status_t (*channel_read)(allblue_channel_t *ch, uint8_t *buf, size_t cap, uint32_t timeout_ms, size_t *out_read);
    allblue_status_t (*channel_read_exact)(allblue_channel_t *ch, uint8_t *buf, size_t len, uint32_t timeout_ms);
    allblue_status_t (*channel_try_read)(allblue_channel_t *ch, uint8_t *buf, size_t cap, size_t *out_read);
    allblue_status_t (*channel_clear_read_buffer)(allblue_channel_t *ch);
    int32_t (*channel_state)(const allblue_channel_t *ch);
    allblue_status_t (*channel_disconnect_reason)(const allblue_channel_t *, int32_t *);
    allblue_status_t (*channel_disconnect_diagnostic)(const allblue_channel_t *);
    allblue_status_t (*channel_net_info)(const allblue_channel_t *, allblue_net_info_t *);
    size_t (*channel_max_packet_size)(const allblue_channel_t *ch);
    allblue_status_t (*channel_close)(allblue_channel_t *ch);
    void (*channel_free)(allblue_channel_t *ch);
    allblue_status_t (*open_custom)(const struct allblue_custom_driver_vtable_t *vtable, size_t ring_capacity, int32_t write_mode, allblue_channel_t **out_ch);
    allblue_status_t (*open_custom_v2)(const allblue_custom_driver_v2_t *, int32_t, size_t, int32_t, allblue_channel_t **);
    allblue_status_t (*custom_sink_disconnect)(const allblue_custom_sink_t *, int32_t);
    void (*custom_sink_push_data)(const allblue_custom_sink_t *p, const uint8_t *data, size_t len);
    void (*custom_sink_push_flow_control)(const allblue_custom_sink_t *p, const uint8_t *data, size_t len);
    void (*custom_sink_notify_write_ready)(const allblue_custom_sink_t *p);
    void (*custom_sink_notify_state)(const allblue_custom_sink_t *p, int32_t state);
    void (*custom_sink_free)(allblue_custom_sink_t *p);
    allblue_status_t (*device_ble_advertisement)(const allblue_device_t *, allblue_ble_advertisement_t *);
    allblue_status_t (*device_ble_service_data)(const allblue_device_t *, size_t, allblue_ble_service_data_t *);
    allblue_status_t (*device_ble_manufacturer_record)(const allblue_device_t *, size_t, allblue_ble_manufacturer_record_t *);
    void (*devices_free)(struct allblue_device_t *p, size_t count);
    allblue_status_t (*devices)(int32_t transport, allblue_device_filter_fn filter, void *user_data, struct allblue_device_t **out_devices, size_t *out_count);
    allblue_status_t (*discover)(int32_t transport, allblue_device_filter_fn filter, allblue_discover_fn on_device, void *user_data, allblue_discoverer_t **out_discoverer);
    allblue_status_t (*discover_watcher_open)(int32_t, size_t, allblue_doorbell_fn, void *, allblue_discover_watcher_t **);
    allblue_status_t (*discover_watcher_try_next)(allblue_discover_watcher_t *, allblue_device_t **);
    void (*discover_watcher_close)(allblue_discover_watcher_t *);
    allblue_status_t (*is_discovering)(int32_t, uint8_t *);
    allblue_status_t (*watch_discovery_state)(int32_t, allblue_discovery_state_watcher_t **);
    allblue_status_t (*discovery_state_next)(const allblue_discovery_state_watcher_t *, uint8_t, int32_t *);
    void (*discovery_state_stop)(const allblue_discovery_state_watcher_t *);
    void (*discovery_state_free)(allblue_discovery_state_watcher_t *);
    void (*discover_stop)(allblue_discoverer_t *p);
    allblue_status_t (*ble_adapter_state)(int32_t *);
    allblue_status_t (*ble_mtu)(const allblue_channel_t *, allblue_ble_mtu_t *);
    allblue_status_t (*ble_profile_info)(const allblue_channel_t *, allblue_ble_profile_info_t *);
    allblue_status_t (*ble_read_characteristic)(allblue_channel_t *, const char *, const char *, uint8_t *, size_t, uint32_t, size_t *);
    allblue_status_t (*ble_watch_adapter_state)(allblue_ble_observer_t **);
    allblue_status_t (*ble_watch_mtu)(const allblue_channel_t *, allblue_ble_observer_t **);
    allblue_status_t (*ble_adapter_state_next)(const allblue_ble_observer_t *, uint32_t, int32_t *);
    allblue_status_t (*ble_mtu_next)(const allblue_ble_observer_t *, uint32_t, allblue_ble_mtu_t *);
    void (*ble_observer_cancel)(const allblue_ble_observer_t *);
    void (*ble_observer_free)(allblue_ble_observer_t *);
    allblue_status_t (*open_ble)(const struct allblue_ble_open_opts_t *opts, allblue_channel_t **out_ch);
    allblue_status_t (*open_classic)(const struct allblue_classic_open_opts_t *opts, allblue_channel_t **out_ch);
    allblue_status_t (*open_usb)(const struct allblue_usb_open_opts_t *opts, allblue_channel_t **out_ch);
    allblue_status_t (*open_serial)(const struct allblue_serial_open_opts_t *opts, allblue_channel_t **out_ch);
    allblue_status_t (*channel_watch)(allblue_channel_t *ch, allblue_watch_data_fn cb, void *user_data, uint64_t *out_watch_id);
    allblue_status_t (*channel_watch_packets)(allblue_channel_t *, allblue_packet_watcher_t, void *, uint64_t *);
    allblue_status_t (*channel_watch_state)(allblue_channel_t *ch, allblue_watch_state_fn cb, void *user_data, uint64_t *out_watch_id);
    allblue_status_t (*channel_unwatch)(allblue_channel_t *ch, uint64_t watch_id);
    allblue_status_t (*open_tcp)(const allblue_tcp_endpoint_t *, allblue_channel_t **);
    allblue_status_t (*open_udp)(const allblue_udp_endpoint_t *, allblue_channel_t **);
    allblue_status_t (*discover_net)(const allblue_net_discovery_options_t *, allblue_net_device_fn, void *, allblue_discoverer_t **);
    allblue_status_t (*wifi_scan)(uint32_t, allblue_wifi_scan_fn, void *);
    allblue_status_t (*wifi_current)(allblue_wifi_info_fn, void *);
    allblue_status_t (*wifi_connect)(const allblue_wifi_config_t *, allblue_wifi_info_fn, void *, allblue_wifi_session_t **);
    allblue_status_t (*wifi_session_close)(allblue_wifi_session_t *);
    allblue_status_t (*net_interfaces)(allblue_net_interface_fn, void *);
    allblue_status_t (*net_accept_udp)(const allblue_discoverer_t *);
    allblue_status_t (*discover_net_with_access)(const allblue_net_discovery_options_t *, uint8_t,
            const struct allblue_open_control_t *, allblue_net_device_fn, void *, allblue_discoverer_t **);
    allblue_status_t (*process_network_acquire)(const allblue_network_binding_t *, struct allblue_process_network_lease_t **);
    allblue_status_t (*process_network_acquire_wifi)(const allblue_wifi_config_t *, uint8_t, struct allblue_process_network_lease_t **);
    allblue_status_t (*process_network_release)(struct allblue_process_network_lease_t *);
    void (*process_network_free)(struct allblue_process_network_lease_t *);
    allblue_status_t (*channel_watch_packet_details)(allblue_channel_t *ch, allblue_packet_detail_fn cb, void *user_data, uint64_t *out_watch_id);
    allblue_status_t (*channel_terminal_error)(const allblue_channel_t *ch);
    allblue_status_t (*ble_prepared_write_report)(const allblue_prepared_write_t *, const char *, int32_t, int32_t,
            const uint8_t *, size_t, allblue_write_submitted_fn, void *, allblue_write_report_t *);
    allblue_status_t (*ble_write_characteristic)(allblue_channel_t *ch, const char *characteristic, int32_t response, int32_t write_mode, const uint8_t *data, size_t len);
    allblue_status_t (*discover_classic)(uint8_t include_cached, allblue_doorbell_fn complete, allblue_device_filter_fn filter, allblue_discover_fn on_device, void *user_data, allblue_discoverer_t **out_discoverer);
    const char *(*net_service_instance_name)(const struct allblue_net_detail_t *detail);
    struct allblue_wifi_cancellation_t *(*wifi_cancellation_new)(void);
    void (*wifi_cancel)(const struct allblue_wifi_cancellation_t *token);
    void (*wifi_cancellation_free)(struct allblue_wifi_cancellation_t *token);
    const struct allblue_wifi_radio_t *(*wifi_access_point_radio)(const struct allblue_wifi_access_point_t *ap);
    const struct allblue_wifi_radio_t *(*wifi_info_radio)(const struct allblue_wifi_info_t *info);
    allblue_status_t (*device_usb_interfaces)(const allblue_device_t *, const allblue_usb_interface_t **, size_t *);
    allblue_status_t (*classic_show_accessory_picker)(uint32_t);
    allblue_status_t (*classic_watch_accessories)(allblue_accessory_watcher **);
    allblue_status_t (*classic_accessory_next)(const allblue_accessory_watcher *, uint8_t, uint8_t *, allblue_device_t **);
    void (*classic_accessory_stop)(const allblue_accessory_watcher *);
    void (*classic_accessory_free)(allblue_accessory_watcher *);
    allblue_status_t (*usb_watch_hotplug)(allblue_usb_hotplug_t **);
    allblue_status_t (*usb_hotplug_next)(const allblue_usb_hotplug_t *, uint32_t, int32_t *, allblue_device_t **);
    void (*usb_hotplug_close)(allblue_usb_hotplug_t *);
    allblue_status_t (*wifi_session_watch_state)(const allblue_wifi_session_t *, allblue_wifi_state_watch_t **);
    allblue_status_t (*wifi_state_next)(const allblue_wifi_state_watch_t *, uint32_t, int32_t *);
    void (*wifi_state_cancel)(const allblue_wifi_state_watch_t *);
    void (*wifi_state_free)(allblue_wifi_state_watch_t *);
} core_api;
extern core_api core;

#define CORE_SYMBOLS(X) \
    X(abi_version) \
    X(last_error_message) \
    X(channel_set_custom_flow) \
    X(channel_write) \
    X(channel_read) \
    X(channel_read_exact) \
    X(channel_try_read) \
    X(channel_clear_read_buffer) \
    X(channel_state) \
    X(channel_max_packet_size) \
    X(channel_close) \
    X(channel_free) \
    X(open_custom) \
    X(custom_sink_push_data) \
    X(custom_sink_push_flow_control) \
    X(custom_sink_notify_write_ready) \
    X(custom_sink_notify_state) \
    X(custom_sink_free) \
    X(devices_free) \
    X(devices) \
    X(discover) \
    X(discover_watcher_open) \
    X(discover_watcher_try_next) \
    X(discover_watcher_close) \
    X(discover_stop) \
    X(open_ble) \
    X(open_classic) \
    X(open_usb) \
    X(open_serial) \
    X(channel_watch) \
    X(channel_watch_state) \
    X(channel_unwatch)

#endif
