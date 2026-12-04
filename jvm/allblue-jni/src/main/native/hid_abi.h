#ifndef HID_ABI_H
#define HID_ABI_H

#include <allblue/allblue_hid.h>

typedef struct {
    allblue_hid_status_t (*is_discovering)(uint8_t *);
    allblue_hid_status_t (*watch_discovery_state)(allblue_hid_discovery_state_watcher_t **);
    allblue_hid_status_t (*discovery_state_next)(const allblue_hid_discovery_state_watcher_t *, uint8_t, int32_t *);
    void (*discovery_state_stop)(const allblue_hid_discovery_state_watcher_t *);
    void (*discovery_state_free)(allblue_hid_discovery_state_watcher_t *);
    allblue_hid_status_t (*discover_status)(const allblue_hid_discoverer_t *);
    const char * (*last_error_message)(void);
    allblue_hid_status_t (*open_custom)(const struct allblue_hid_custom_vtable_t *vtable, allblue_hid_device_t **out_dev);
    allblue_hid_status_t (*input_sink_push)(allblue_hid_input_sink_t *sink, uint8_t report_id, const uint8_t *payload, size_t len);
    allblue_hid_status_t (*input_sink_disconnect)(allblue_hid_input_sink_t *sink);
    void (*input_sink_free)(allblue_hid_input_sink_t *sink);
    allblue_hid_status_t (*open_control_new)(const allblue_hid_open_retry_t *, allblue_hid_open_control_t **);
    void (*open_control_cancel)(const allblue_hid_open_control_t *);
    void (*open_control_free)(allblue_hid_open_control_t *);
    allblue_hid_status_t (*open_with_control)(const char *, const allblue_hid_open_control_t *, allblue_hid_device_t **);
    allblue_hid_status_t (*open_android_fd)(int32_t, uint8_t, allblue_hid_device_t **);
    allblue_hid_status_t (*open_android_fd_with_control)(int32_t, uint8_t, const allblue_hid_open_control_t *, allblue_hid_device_t **);
    allblue_hid_status_t (*open)(const char *device_id_or_path, allblue_hid_device_t **out_dev);
    allblue_hid_status_t (*clear_read_buffer)(allblue_hid_device_t *dev);
    allblue_hid_status_t (*close)(allblue_hid_device_t *dev);
    void (*free)(allblue_hid_device_t *dev);
    allblue_hid_status_t (*write_output_report)(allblue_hid_device_t *dev, uint8_t report_id, const uint8_t *payload, size_t len, size_t *out_written);
    allblue_hid_status_t (*prepare_output_write)(const allblue_hid_device_t *, allblue_hid_prepared_write_t **);
    allblue_hid_status_t (*prepared_output_write_report)(const allblue_hid_prepared_write_t *, uint8_t,
            const uint8_t *, size_t, allblue_hid_submitted_fn, void *, allblue_hid_write_report_t *);
    void (*prepared_write_free)(allblue_hid_prepared_write_t *);
    allblue_hid_status_t (*cancel_writes)(const allblue_hid_device_t *);
    allblue_hid_status_t (*read_input_report)(allblue_hid_device_t *dev, uint8_t *out_report_id, uint8_t *buf, size_t cap, int64_t timeout_ms, size_t *out_len);
    allblue_hid_status_t (*send_feature_report)(allblue_hid_device_t *dev, uint8_t report_id, const uint8_t *payload, size_t len);
    allblue_hid_status_t (*get_feature_report)(allblue_hid_device_t *dev, uint8_t report_id, uint8_t *buf, size_t cap, size_t *out_len);
    allblue_hid_status_t (*discover)(allblue_hid_filter_fn filter, allblue_hid_discover_fn on_device, void *user_data, allblue_hid_discoverer_t **out);
    void (*discover_stop)(allblue_hid_discoverer_t *p);
    allblue_hid_status_t (*devices)(allblue_hid_filter_fn filter, void *user_data, struct allblue_hid_info_t **out_list, size_t *out_count);
    void (*devices_free)(struct allblue_hid_info_t *p, size_t count);
    allblue_hid_status_t (*watch_input_reports)(allblue_hid_device_t *dev, allblue_hid_watch_report_fn cb, void *user_data, uint64_t *out_watch_id);
    allblue_hid_status_t (*unwatch)(allblue_hid_device_t *dev, uint64_t watch_id);
} hid_api;
extern hid_api hid;

#define HID_SYMBOLS(X) \
    X(last_error_message) \
    X(open_custom) \
    X(input_sink_push) \
    X(input_sink_disconnect) \
    X(input_sink_free) \
    X(open) \
    X(clear_read_buffer) \
    X(close) \
    X(free) \
    X(write_output_report) \
    X(read_input_report) \
    X(send_feature_report) \
    X(get_feature_report) \
    X(discover) \
    X(discover_stop) \
    X(devices) \
    X(devices_free) \
    X(watch_input_reports) \
    X(unwatch)

#endif
