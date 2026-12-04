"""ABI declarations from the public C header."""
from importlib import import_module

ffi = import_module("cffi").FFI()
ffi.cdef("""
enum {
    ALLBLUE_HID_OK = 0,
    ALLBLUE_HID_ERR_INVALID_ARG = -1,
    ALLBLUE_HID_ERR_NOT_FOUND = -2,
    ALLBLUE_HID_ERR_PERMISSION = -3,
    ALLBLUE_HID_ERR_TIMEOUT = -4,
    ALLBLUE_HID_ERR_DISCONNECTED = -5,
    ALLBLUE_HID_ERR_PACKET_TOO_BIG = -6,
    ALLBLUE_HID_ERR_UNSUPPORTED = -7,
    ALLBLUE_HID_ERR_BUSY = -8,
    ALLBLUE_HID_ERR_IO = -9,
    ALLBLUE_HID_ERR_INTERNAL = -10,
    ALLBLUE_HID_ERR_CANCELLED = -11
};
enum {
    ALLBLUE_HID_BUS_UNKNOWN = 0,
    ALLBLUE_HID_BUS_USB = 1,
    ALLBLUE_HID_BUS_BLUETOOTH = 2,
    ALLBLUE_HID_BUS_BLE_HOGP = 3
};

typedef struct allblue_hid_device allblue_hid_device;

typedef struct allblue_hid_discover_watcher allblue_hid_discover_watcher;

typedef struct allblue_hid_discoverer allblue_hid_discoverer;

typedef struct allblue_hid_input_sink allblue_hid_input_sink;

typedef struct allblue_hid_watcher allblue_hid_watcher;

typedef int32_t allblue_hid_status_t;

typedef struct allblue_hid_input_sink allblue_hid_input_sink_t;

typedef struct allblue_hid_custom_vtable_t {
  uint32_t struct_size;
  void *user_data;
  void (*bind)(void*, allblue_hid_input_sink_t*);
  int32_t (*write_output)(void*, uint8_t, const uint8_t*, size_t, size_t*);
  int32_t (*send_feature)(void*, uint8_t, const uint8_t*, size_t);
  int32_t (*get_feature)(void*, uint8_t, uint8_t*, size_t, size_t*);
  void (*destroy)(void*);
} allblue_hid_custom_vtable_t;

typedef struct allblue_hid_device allblue_hid_device_t;
typedef struct allblue_hid_prepared_write allblue_hid_prepared_write_t;
typedef void (*allblue_hid_submitted_fn)(void*);
typedef struct allblue_hid_write_report_t {
  uint32_t struct_size;
  int32_t outcome;
  int32_t confirmation;
  allblue_hid_status_t status;
  size_t confirmed_bytes;
  size_t submitted_unknown_bytes;
  size_t unsubmitted_bytes;
  uint8_t observes_submission;
} allblue_hid_write_report_t;
allblue_hid_status_t allblue_hid_prepare_output_write(const allblue_hid_device_t *, allblue_hid_prepared_write_t **);
allblue_hid_status_t allblue_hid_prepared_output_write_report(const allblue_hid_prepared_write_t *,
  uint8_t, const uint8_t *, size_t, allblue_hid_submitted_fn, void *, allblue_hid_write_report_t *);
void allblue_hid_prepared_write_free(allblue_hid_prepared_write_t *);
allblue_hid_status_t allblue_hid_cancel_writes(const allblue_hid_device_t *);

typedef struct allblue_hid_info_t {
  uint32_t struct_size;
  const char *id;
  const char *path;
  uint16_t vid;
  uint16_t pid;
  uint16_t release_number;
  uint16_t usage_page;
  uint16_t usage;
  int32_t bus_type;
  const char *serial_number;
  const char *manufacturer;
  const char *product;
  size_t max_input_report_len;
  size_t max_output_report_len;
  size_t max_feature_report_len;
} allblue_hid_info_t;

typedef uint8_t (*allblue_hid_filter_fn)(const struct allblue_hid_info_t*, void*);

typedef void (*allblue_hid_discover_fn)(const struct allblue_hid_info_t*, void*);

typedef struct allblue_hid_discoverer allblue_hid_discoverer_t;

typedef void (*allblue_hid_doorbell_fn)(void*);

typedef struct allblue_hid_discover_watcher allblue_hid_discover_watcher_t;

typedef void (*allblue_hid_watch_report_fn)(uint8_t, const uint8_t*, size_t, void*);

typedef struct allblue_hid_watcher allblue_hid_watcher_t;

typedef struct allblue_hid_discovery_state_watcher_t allblue_hid_discovery_state_watcher_t;
allblue_hid_status_t allblue_hid_is_discovering(uint8_t *);
allblue_hid_status_t allblue_hid_watch_discovery_state(allblue_hid_discovery_state_watcher_t **);
allblue_hid_status_t allblue_hid_discovery_state_next(const allblue_hid_discovery_state_watcher_t *, uint8_t, int32_t *);
void allblue_hid_discovery_state_stop(const allblue_hid_discovery_state_watcher_t *);
void allblue_hid_discovery_state_free(allblue_hid_discovery_state_watcher_t *);

typedef struct allblue_hid_open_retry_t {
    uint32_t struct_size, max_attempts, delay_ms, timeout_ms;
} allblue_hid_open_retry_t;
typedef struct allblue_hid_open_control_t allblue_hid_open_control_t;
allblue_hid_status_t allblue_hid_open_control_new(const allblue_hid_open_retry_t *, allblue_hid_open_control_t **);
void allblue_hid_open_control_cancel(const allblue_hid_open_control_t *);
void allblue_hid_open_control_free(allblue_hid_open_control_t *);
allblue_hid_status_t allblue_hid_open_with_control(const char *, const allblue_hid_open_control_t *, allblue_hid_device_t **);
allblue_hid_status_t allblue_hid_open_android_fd_with_control(int32_t, uint8_t, const allblue_hid_open_control_t *, allblue_hid_device_t **);

const char *allblue_hid_last_error_message(void);

allblue_hid_status_t allblue_hid_open_custom(const struct allblue_hid_custom_vtable_t *vtable,
                                             allblue_hid_device_t **out_dev);

allblue_hid_status_t allblue_hid_input_sink_push(allblue_hid_input_sink_t *sink,
                                                 uint8_t report_id,
                                                 const uint8_t *payload,
                                                 size_t len);

allblue_hid_status_t allblue_hid_input_sink_disconnect(allblue_hid_input_sink_t *sink);

void allblue_hid_input_sink_free(allblue_hid_input_sink_t *sink);

allblue_hid_status_t allblue_hid_open(const char *device_id_or_path,
                                      allblue_hid_device_t **out_dev);

allblue_hid_status_t allblue_hid_open_android_fd(int32_t fd,
                                                 uint8_t interface_number,
                                                 allblue_hid_device_t **out_dev);

allblue_hid_status_t allblue_hid_close(allblue_hid_device_t *dev);

void allblue_hid_free(allblue_hid_device_t *dev);

allblue_hid_status_t allblue_hid_write_output_report(allblue_hid_device_t *dev,
                                                     uint8_t report_id,
                                                     const uint8_t *payload,
                                                     size_t len,
                                                     size_t *out_written);

allblue_hid_status_t allblue_hid_read_input_report(allblue_hid_device_t *dev,
                                                   uint8_t *out_report_id,
                                                   uint8_t *buf,
                                                   size_t cap,
                                                   int64_t timeout_ms,
                                                   size_t *out_len);

allblue_hid_status_t allblue_hid_clear_read_buffer(allblue_hid_device_t *dev);

allblue_hid_status_t allblue_hid_send_feature_report(allblue_hid_device_t *dev,
                                                     uint8_t report_id,
                                                     const uint8_t *payload,
                                                     size_t len);

allblue_hid_status_t allblue_hid_get_feature_report(allblue_hid_device_t *dev,
                                                    uint8_t report_id,
                                                    uint8_t *buf,
                                                    size_t cap,
                                                    size_t *out_len);

allblue_hid_status_t allblue_hid_discover(allblue_hid_filter_fn filter,
                                          allblue_hid_discover_fn on_device,
                                          void *user_data,
                                          allblue_hid_discoverer_t **out);

void allblue_hid_discover_stop(allblue_hid_discoverer_t *p);

allblue_hid_status_t allblue_hid_discover_watcher_open(size_t queue_capacity,
                                                       allblue_hid_doorbell_fn on_readable,
                                                       void *user_data,
                                                       allblue_hid_discover_watcher_t **out);

allblue_hid_status_t allblue_hid_discover_watcher_try_next(allblue_hid_discover_watcher_t *p,
                                                           struct allblue_hid_info_t **out);

void allblue_hid_discover_watcher_close(allblue_hid_discover_watcher_t *p);

allblue_hid_status_t allblue_hid_devices(allblue_hid_filter_fn filter,
                                         void *user_data,
                                         struct allblue_hid_info_t **out_list,
                                         size_t *out_count);

void allblue_hid_devices_free(struct allblue_hid_info_t *p, size_t count);

allblue_hid_status_t allblue_hid_watch_input_reports(allblue_hid_device_t *dev,
                                                     allblue_hid_watch_report_fn cb,
                                                     void *user_data,
                                                     uint64_t *out_watch_id);

allblue_hid_status_t allblue_hid_unwatch(allblue_hid_device_t *dev, uint64_t watch_id);

allblue_hid_status_t allblue_hid_watcher_open(allblue_hid_device_t *dev,
                                              size_t queue_capacity,
                                              allblue_hid_doorbell_fn on_readable,
                                              void *user_data,
                                              allblue_hid_watcher_t **out);

allblue_hid_status_t allblue_hid_watcher_try_read(allblue_hid_watcher_t *p,
                                                  uint8_t *out_report_id,
                                                  uint8_t *buf,
                                                  size_t cap,
                                                  size_t *out_len);

void allblue_hid_watcher_close(allblue_hid_watcher_t *p);
""")
