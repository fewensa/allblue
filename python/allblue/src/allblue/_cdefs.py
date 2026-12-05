"""ABI declarations from the public C header."""
from importlib import import_module

ffi = import_module("cffi").FFI()
ffi.cdef("""
typedef enum allblue_status_t {
    ALLBLUE_OK                 =  0,
    ALLBLUE_ERR_INVALID_ARG    = -1,
    ALLBLUE_ERR_NOT_FOUND      = -2,
    ALLBLUE_ERR_PERMISSION     = -3,
    ALLBLUE_ERR_TIMEOUT        = -4,
    ALLBLUE_ERR_DISCONNECTED   = -5,
    ALLBLUE_ERR_PACKET_TOO_BIG = -6,
    ALLBLUE_ERR_UNSUPPORTED    = -7,
    ALLBLUE_ERR_BUSY           = -8,
    ALLBLUE_ERR_IO             = -9,
    ALLBLUE_ERR_INTERNAL       = -10,
    ALLBLUE_ERR_CANCELLED      = -11,
} allblue_status_t;

typedef enum allblue_transport_t {
    ALLBLUE_TRANSPORT_ALL     = 0,
    ALLBLUE_TRANSPORT_BLE     = 1,
    ALLBLUE_TRANSPORT_CLASSIC = 2,
    ALLBLUE_TRANSPORT_USB     = 3,
    ALLBLUE_TRANSPORT_SERIAL  = 4,
    ALLBLUE_TRANSPORT_NET     = 5,
} allblue_transport_t;

typedef enum allblue_conn_state_t {
    ALLBLUE_STATE_CONNECTING    = 0,
    ALLBLUE_STATE_CONNECTED     = 1,
    ALLBLUE_STATE_DISCONNECTING = 2,
    ALLBLUE_STATE_DISCONNECTED  = 3,
} allblue_conn_state_t;

typedef enum allblue_write_mode_t {
    ALLBLUE_WRITE_DEFAULT       = 0,
    ALLBLUE_WRITE_SINGLE_PACKET = 1,
    ALLBLUE_WRITE_CHUNKED       = 2,
    ALLBLUE_WRITE_IVT_FF03      = 3,
    ALLBLUE_WRITE_CUSTOM_FLOW   = 1000,
} allblue_write_mode_t;

typedef enum allblue_ble_profile_t {
    ALLBLUE_BLE_PROFILE_AUTO     = 0,
    ALLBLUE_BLE_PROFILE_IVT_FF00 = 1,
    ALLBLUE_BLE_PROFILE_FSC_UART = 2,
    ALLBLUE_BLE_PROFILE_CUSTOM   = 1000,
} allblue_ble_profile_t;

typedef enum allblue_usb_backend_t {
    ALLBLUE_USB_BACKEND_AUTO     = 0,
    ALLBLUE_USB_BACKEND_USBPRINT = 1,
    ALLBLUE_USB_BACKEND_WINUSB   = 2,
    ALLBLUE_USB_BACKEND_LIBUSB   = 3,
} allblue_usb_backend_t;

typedef allblue_conn_state_t allblue_state_t;

typedef struct allblue_channel allblue_channel;

typedef struct allblue_discover_watcher allblue_discover_watcher;

typedef struct allblue_discoverer allblue_discoverer;

typedef struct allblue_watcher allblue_watcher;

typedef struct allblue_channel allblue_channel_t;
typedef struct allblue_net_info_t {
  char local_ip[46], remote_ip[46];
  uint16_t local_port, remote_port;
  uint32_t local_scope_id, remote_scope_id;
} allblue_net_info_t;
allblue_status_t allblue_channel_net_info(const allblue_channel_t*, allblue_net_info_t*);

typedef void (*allblue_flow_parse_fn)(const uint8_t*, size_t, int32_t*, int32_t*, void*);

typedef struct allblue_custom_flow_t {
  uint32_t struct_size;
  uint32_t initial_credits;
  uint32_t initial_mtu;
  allblue_flow_parse_fn parse_fn;
  void *user_data;
} allblue_custom_flow_t;

typedef struct allblue_custom_sink {
  uint32_t struct_size;
} allblue_custom_sink;

typedef struct allblue_custom_sink allblue_custom_sink_t;

typedef struct allblue_custom_driver_vtable_t {
  uint32_t struct_size;
  void *driver_ctx;
  void (*on_bind_sink)(void*, allblue_custom_sink_t*);
  size_t (*max_packet_size)(void*);
  uint8_t (*is_write_ready)(void*);
  allblue_status_t (*write_packet)(void*, const uint8_t*, size_t, size_t*);
  allblue_status_t (*close)(void*);
  void (*destroy)(void*);
} allblue_custom_driver_vtable_t;

typedef struct allblue_device_t {
  uint32_t struct_size;
  const char *id;
  const char *name;
  int32_t transport;
  int16_t rssi;
  uint8_t connectable;
  uint8_t paired;
  uint16_t vid;
  uint16_t pid;
  int32_t interface_number;
  const char *serial_number;
  const char *path;
  const uint8_t *manufacturer_data;
  size_t manufacturer_data_len;
  uint16_t manufacturer_company_id;
  const char *const *service_uuids;
  size_t service_uuids_len;
} allblue_device_t;

typedef uint8_t (*allblue_device_filter_fn)(const struct allblue_device_t*, void*);

typedef void (*allblue_discover_fn)(const struct allblue_device_t*, void*);

typedef struct allblue_discoverer allblue_discoverer_t;

typedef void (*allblue_doorbell_fn)(void*);

typedef struct allblue_discover_watcher allblue_discover_watcher_t;

typedef struct allblue_ble_uuid_match_t {
  int32_t kind;
  const char *value;
} allblue_ble_uuid_match_t;

typedef struct allblue_ble_profile_candidate_t {
  struct allblue_ble_uuid_match_t service;
  struct allblue_ble_uuid_match_t write;
  struct allblue_ble_uuid_match_t notify;
  struct allblue_ble_uuid_match_t flow;
} allblue_ble_profile_candidate_t;

typedef struct allblue_ble_open_opts_t {
  uint32_t struct_size;
  const char *device_id;
  int32_t profile;
  const char *service_uuid;
  const char *write_uuid;
  const char *notify_uuid;
  const char *flow_uuid;
  int32_t write_with_response;
  int32_t write_mode;
  size_t override_chunk_size;
  const struct allblue_custom_flow_t *custom_flow;
  uint32_t connect_timeout_ms;
  size_t ring_capacity;
  uint16_t preferred_mtu;
  uint8_t ivt_fallback_on_credit_timeout;
  uint32_t write_stall_timeout_ms;
  size_t service_selection_order;
  const allblue_ble_profile_candidate_t *profile_candidates;
  size_t profile_candidate_count;
  uint32_t inter_chunk_delay_ms;
} allblue_ble_open_opts_t;

typedef struct allblue_classic_open_opts_t {
  uint32_t struct_size;
  const char *device_id;
  const char *spp_uuid;
  const char *mfi_protocol;
  uint8_t secure;
  uint32_t connect_timeout_ms;
  size_t ring_capacity;
  uint8_t rfcomm_channel;
  size_t overflow_policy;
} allblue_classic_open_opts_t;

typedef struct allblue_usb_open_opts_t {
  uint32_t struct_size;
  uint16_t vid;
  uint16_t pid;
  const char *serial_number;
  int32_t interface_number;
  int32_t in_endpoint;
  int32_t out_endpoint;
  int32_t backend;
  int32_t android_fd;
  uint32_t open_timeout_ms;
  size_t ring_capacity;
  const char *device_id;
  uint8_t has_configuration_value;
  uint8_t configuration_value;
  uint8_t has_alternate_setting;
  uint8_t alternate_setting;
  // Zero uses the backend default, positive enables detach, negative disables it.
  int8_t detach_kernel_driver;
  size_t zero_length_in_policy;
} allblue_usb_open_opts_t;

typedef struct allblue_serial_open_opts_t {
  uint32_t struct_size;
  const char *path;
  uint32_t baud_rate;
  uint8_t data_bits;
  uint8_t parity;
  uint8_t stop_bits;
  uint8_t flow_control;
  int32_t android_fd;
  uint16_t vid;
  uint16_t pid;
  size_t ring_capacity;
} allblue_serial_open_opts_t;

typedef void (*allblue_watch_data_fn)(const uint8_t*, size_t, void*);

typedef void (*allblue_packet_watcher_t)(const uint8_t*, size_t, const char*, const char*, void*);

typedef struct allblue_packet_detail_t {
  const uint8_t *data;
  size_t length;
  uint8_t kind;
  const char *service_uuid;
  const char *characteristic_uuid;
  const char *remote_ip;
  uint16_t remote_port;
  const char *source;
} allblue_packet_detail_t;

typedef void (*allblue_packet_detail_fn)(const struct allblue_packet_detail_t*, void*);

typedef void (*allblue_watch_state_fn)(int32_t, void*);

typedef struct allblue_watcher allblue_watcher_t;

allblue_status_t allblue_channel_watch_packet_details(allblue_channel_t *ch, allblue_packet_detail_fn cb, void *user_data, uint64_t *out_watch_id);
allblue_status_t allblue_discover_classic(uint8_t include_cached, allblue_doorbell_fn complete, allblue_device_filter_fn filter, allblue_discover_fn on_device, void *user_data, allblue_discoverer_t **out_discoverer);
allblue_status_t allblue_ble_write_characteristic(allblue_channel_t *ch, const char *characteristic, int32_t response, int32_t write_mode, const uint8_t *data, size_t len);
uint32_t allblue_abi_version(void);

const char *allblue_version_string(void);

const char *allblue_last_error_message(void);

allblue_status_t allblue_channel_set_custom_flow(allblue_channel_t *ch,
                                                 const struct allblue_custom_flow_t *flow);

allblue_status_t allblue_channel_write(allblue_channel_t *ch,
                                       const uint8_t *data,
                                       size_t len,
                                       int32_t write_mode);

allblue_status_t allblue_channel_read(allblue_channel_t *ch,
                                      uint8_t *buf,
                                      size_t cap,
                                      uint32_t timeout_ms,
                                      size_t *out_read);

allblue_status_t allblue_channel_read_exact(allblue_channel_t *ch,
                                            uint8_t *buf,
                                            size_t len,
                                            uint32_t timeout_ms);

allblue_status_t allblue_channel_try_read(allblue_channel_t *ch,
                                          uint8_t *buf,
                                          size_t cap,
                                          size_t *out_read);

allblue_status_t allblue_channel_clear_read_buffer(allblue_channel_t *ch);

int32_t allblue_channel_state(const allblue_channel_t *ch);

size_t allblue_channel_max_packet_size(const allblue_channel_t *ch);

allblue_status_t allblue_channel_close(allblue_channel_t *ch);

void allblue_channel_free(allblue_channel_t *ch);

allblue_status_t allblue_open_custom(const struct allblue_custom_driver_vtable_t *vtable,
                                     size_t ring_capacity,
                                     int32_t write_mode,
                                     allblue_channel_t **out_ch);

void allblue_custom_sink_push_data(const allblue_custom_sink_t *p, const uint8_t *data, size_t len);

void allblue_custom_sink_push_flow_control(const allblue_custom_sink_t *p,
                                           const uint8_t *data,
                                           size_t len);

void allblue_custom_sink_notify_write_ready(const allblue_custom_sink_t *p);

void allblue_custom_sink_notify_state(const allblue_custom_sink_t *p, int32_t state);

void allblue_custom_sink_free(allblue_custom_sink_t *p);

void allblue_devices_free(struct allblue_device_t *p, size_t count);

allblue_status_t allblue_devices(int32_t transport,
                                 allblue_device_filter_fn filter,
                                 void *user_data,
                                 struct allblue_device_t **out_devices,
                                 size_t *out_count);

allblue_status_t allblue_discover(int32_t transport,
                                  allblue_device_filter_fn filter,
                                  allblue_discover_fn on_device,
                                  void *user_data,
                                  allblue_discoverer_t **out_discoverer);

void allblue_discover_stop(allblue_discoverer_t *p);

allblue_status_t allblue_discover_watcher_open(int32_t transport,
                                               size_t queue_capacity,
                                               allblue_doorbell_fn on_readable,
                                               void *user_data,
                                               allblue_discover_watcher_t **out_watcher);

allblue_status_t allblue_discover_watcher_try_next(allblue_discover_watcher_t *watcher,
                                                   struct allblue_device_t **out_device);

void allblue_discover_watcher_close(allblue_discover_watcher_t *p);

allblue_status_t allblue_open_ble(const struct allblue_ble_open_opts_t *opts,
                                  allblue_channel_t **out_ch);

allblue_status_t allblue_open_classic(const struct allblue_classic_open_opts_t *opts,
                                      allblue_channel_t **out_ch);

allblue_status_t allblue_open_usb(const struct allblue_usb_open_opts_t *opts,
                                  allblue_channel_t **out_ch);

allblue_status_t allblue_open_serial(const struct allblue_serial_open_opts_t *opts,
                                     allblue_channel_t **out_ch);

allblue_status_t allblue_channel_watch(allblue_channel_t *ch,
                                       allblue_watch_data_fn cb,
                                       void *user_data,
                                       uint64_t *out_watch_id);

allblue_status_t allblue_channel_watch_packets(allblue_channel_t *ch,
                                               allblue_packet_watcher_t cb,
                                               void *user_data,
                                               uint64_t *out_watch_id);

allblue_status_t allblue_channel_watch_state(allblue_channel_t *ch,
                                             allblue_watch_state_fn cb,
                                             void *user_data,
                                             uint64_t *out_watch_id);

allblue_status_t allblue_channel_unwatch(allblue_channel_t *ch, uint64_t watch_id);

allblue_status_t allblue_watcher_open(allblue_channel_t *ch,
                                      size_t queue_capacity,
                                      allblue_doorbell_fn on_readable,
                                      void *user_data,
                                      allblue_watcher_t **out_watcher);

allblue_status_t allblue_watcher_try_read(allblue_watcher_t *watcher,
                                          uint8_t *buf,
                                          size_t cap,
                                          size_t *out_read);

void allblue_watcher_close(allblue_watcher_t *p);

typedef struct allblue_discovery_state_watcher allblue_discovery_state_watcher_t;
allblue_status_t allblue_is_discovering(int32_t transport, uint8_t *out);
allblue_status_t allblue_watch_discovery_state(int32_t transport, allblue_discovery_state_watcher_t **out);
typedef struct allblue_wifi_session_t allblue_wifi_session_t;
typedef struct allblue_wifi_state_watch_t allblue_wifi_state_watch_t;
allblue_status_t allblue_wifi_session_watch_state(const allblue_wifi_session_t *, allblue_wifi_state_watch_t **);
allblue_status_t allblue_wifi_state_next(const allblue_wifi_state_watch_t *, uint32_t, int32_t *);
void allblue_wifi_state_cancel(const allblue_wifi_state_watch_t *);
void allblue_wifi_state_free(allblue_wifi_state_watch_t *);
allblue_status_t allblue_discovery_state_next(const allblue_discovery_state_watcher_t *watcher, uint8_t wait, int32_t *out);
void allblue_discovery_state_stop(const allblue_discovery_state_watcher_t *watcher);
typedef struct allblue_ble_mtu_t {
  uint32_t att_mtu;
  uint32_t max_write_payload;
  uint32_t peer_limit;
  uint32_t effective_payload;
} allblue_ble_mtu_t;

typedef struct allblue_ble_profile_info_t {
  char service_uuid[37];
  char write_uuid[37];
  char notify_uuid[37];
  char flow_uuid[37];
  int32_t write_with_response;
  int32_t write_mode;
} allblue_ble_profile_info_t;

typedef struct allblue_ble_observer allblue_ble_observer_t;

typedef struct allblue_ble_metadata_t {
  const char *local_name;
  uint8_t has_tx_power_level;
  int16_t tx_power_level;
  size_t service_data_count;
} allblue_ble_metadata_t;

typedef struct allblue_ble_service_data_t {
  const char *uuid;
  size_t uuid_len;
  const uint8_t *data;
  size_t data_len;
} allblue_ble_service_data_t;

typedef struct allblue_ble_advertisement_t {
  struct allblue_ble_metadata_t metadata;
  const char *address;
  size_t manufacturer_record_count;
} allblue_ble_advertisement_t;

typedef struct allblue_ble_manufacturer_record_t {
  uint16_t company_id;
  const uint8_t *data;
  size_t data_len;
} allblue_ble_manufacturer_record_t;

allblue_status_t allblue_ble_adapter_state(int32_t *out);
allblue_status_t allblue_ble_mtu(const allblue_channel_t *ch, struct allblue_ble_mtu_t *out);
allblue_status_t allblue_ble_profile_info(const allblue_channel_t *ch, struct allblue_ble_profile_info_t *out);
allblue_status_t allblue_ble_watch_adapter_state(allblue_ble_observer_t **out);
allblue_status_t allblue_ble_watch_mtu(const allblue_channel_t *ch, allblue_ble_observer_t **out);
allblue_status_t allblue_ble_adapter_state_next(const allblue_ble_observer_t *w, uint32_t timeout_ms, int32_t *out);
allblue_status_t allblue_ble_mtu_next(const allblue_ble_observer_t *w, uint32_t timeout_ms, struct allblue_ble_mtu_t *out);
void allblue_ble_observer_cancel(const allblue_ble_observer_t *w);
void allblue_ble_observer_free(allblue_ble_observer_t *w);
allblue_status_t allblue_ble_read_characteristic(allblue_channel_t *ch, const char *service_uuid, const char *characteristic_uuid, uint8_t *buf, size_t cap, uint32_t timeout_ms, size_t *out_read);
allblue_status_t allblue_device_ble_metadata(const struct allblue_device_t *device, struct allblue_ble_metadata_t *out);
allblue_status_t allblue_device_ble_service_data(const struct allblue_device_t *device, size_t index, struct allblue_ble_service_data_t *out);
allblue_status_t allblue_device_ble_advertisement(const struct allblue_device_t *device, struct allblue_ble_advertisement_t *out);
allblue_status_t allblue_device_ble_manufacturer_record(const struct allblue_device_t *device, size_t index, struct allblue_ble_manufacturer_record_t *out);

void allblue_discovery_state_free(allblue_discovery_state_watcher_t *watcher);

typedef struct allblue_prepared_write allblue_prepared_write_t;
typedef void (*allblue_write_submitted_fn)(void *);
typedef struct allblue_write_report_t {
    uint32_t struct_size;
    int32_t outcome;
    int32_t confirmation;
    allblue_status_t status;
    size_t confirmed_bytes;
    size_t submitted_unknown_bytes;
    size_t unsubmitted_bytes;
    uint8_t observes_submission;
} allblue_write_report_t;
allblue_status_t allblue_channel_prepare_write(const allblue_channel_t *, allblue_prepared_write_t **);
allblue_status_t allblue_prepared_write_report(const allblue_prepared_write_t *, const uint8_t *, size_t,
    int32_t, allblue_write_submitted_fn, void *, allblue_write_report_t *);
allblue_status_t allblue_ble_prepared_write_report(const allblue_prepared_write_t *, const char *, int32_t,
    int32_t, const uint8_t *, size_t, allblue_write_submitted_fn, void *, allblue_write_report_t *);
void allblue_prepared_write_free(allblue_prepared_write_t *);
allblue_status_t allblue_channel_cancel_writes(allblue_channel_t *);
allblue_status_t allblue_channel_disconnect_reason(const allblue_channel_t *, int32_t *);
allblue_status_t allblue_channel_disconnect_diagnostic(const allblue_channel_t *);
struct allblue_accessory_watcher;
allblue_status_t allblue_classic_show_accessory_picker(uint32_t timeout_ms);
allblue_status_t allblue_classic_watch_accessories(struct allblue_accessory_watcher **out);
allblue_status_t allblue_classic_accessory_next(const struct allblue_accessory_watcher *, uint8_t wait, uint8_t *attached, allblue_device_t **device);
void allblue_classic_accessory_stop(const struct allblue_accessory_watcher *);
void allblue_classic_accessory_free(struct allblue_accessory_watcher *);
""")

ffi.cdef("""
typedef struct allblue_open_retry_t {
    uint32_t struct_size, max_attempts, delay_ms, timeout_ms;
} allblue_open_retry_t;
typedef struct allblue_open_control_t allblue_open_control_t;
allblue_status_t allblue_open_control_new(const allblue_open_retry_t *, allblue_open_control_t **);
void allblue_open_control_cancel(const allblue_open_control_t *);
void allblue_open_control_free(allblue_open_control_t *);
typedef struct allblue_endpoint_t { uint32_t struct_size; int32_t kind; const void *options; } allblue_endpoint_t;
typedef struct allblue_open_options_t { uint32_t struct_size; uint8_t interactive; const allblue_open_control_t *control; } allblue_open_options_t;
allblue_status_t allblue_open_with_options(const allblue_endpoint_t *endpoint, const allblue_open_options_t *options, allblue_channel_t **out_ch);
""")

ffi.cdef("""
typedef struct allblue_access_request_t {
    uint32_t struct_size;
    int32_t operation, transport;
    const allblue_endpoint_t *endpoint;
    const allblue_open_control_t *control;
} allblue_access_request_t;
typedef struct allblue_access_result_t allblue_access_result_t;
allblue_status_t allblue_request_access(const allblue_access_request_t *, allblue_access_result_t **);
allblue_status_t allblue_access_status(const allblue_access_request_t *, allblue_access_result_t **);
uint32_t allblue_supported_transports(void);
const char *allblue_access_result_message(const allblue_access_result_t *);
int32_t allblue_access_result_status(const allblue_access_result_t *);
const allblue_endpoint_t *allblue_access_result_endpoint(const allblue_access_result_t *);
void allblue_access_result_free(allblue_access_result_t *);
allblue_status_t allblue_discover_with_options(int32_t transport, uint8_t interactive,
    allblue_device_filter_fn filter, allblue_discover_fn callback, void *ctx, allblue_discoverer_t **out);

typedef struct allblue_custom_write_t {
  uint32_t struct_size;
  void *context;
  uint8_t (*is_cancelled)(void*);
  void (*submitted)(void*);
} allblue_custom_write_t;

typedef struct allblue_custom_gatt_t {
  uint32_t struct_size;
  uint8_t observes_mtu;
  allblue_status_t (*profile_info)(void*, struct allblue_ble_profile_info_t*);
  allblue_status_t (*read_value)(void*, const char*, const char*, uint32_t, uint8_t*, size_t, size_t*);
  allblue_status_t (*mtu)(void*, uint32_t, struct allblue_ble_mtu_t*);
} allblue_custom_gatt_t;

typedef struct allblue_custom_driver_v2_t {
  uint32_t struct_size;
  void *driver_ctx;
  int32_t framing;
  int32_t confirmation;
  uint8_t observes_submission;
  allblue_status_t (*attach)(void*, allblue_custom_sink_t*);
  void (*detach)(void*, allblue_custom_sink_t*);
  size_t (*max_packet_size)(void*);
  uint8_t (*is_write_ready)(void*);
  allblue_status_t (*write_packet)(void*, const uint8_t*, size_t, const struct allblue_custom_write_t*, size_t*, uint8_t*);
  allblue_status_t (*close)(void*);
  void (*destroy)(void*);
    const struct allblue_custom_gatt_t *gatt;
} allblue_custom_driver_v2_t;
allblue_status_t allblue_open_custom_v2(const allblue_custom_driver_v2_t *, int32_t, size_t, int32_t, allblue_channel_t **);
allblue_status_t allblue_custom_sink_disconnect(const allblue_custom_sink_t *, int32_t);
allblue_status_t allblue_open_control_remaining(const allblue_open_control_t *, uint32_t *);
""")


ffi.cdef("""
typedef struct allblue_pairing_dialog_t allblue_pairing_dialog_t;
typedef struct allblue_pairing_prompt_t {
    uint64_t ticket;
    int32_t kind, passkey_or_minus_one;
    const char *device_id, *display_pin;
} allblue_pairing_prompt_t;
int32_t allblue_pairing_dialog_new(uint32_t, allblue_pairing_dialog_t **);
int32_t allblue_request_access_with_pairing_dialog(const allblue_access_request_t *, const allblue_pairing_dialog_t *, allblue_access_result_t **);
int32_t allblue_pairing_dialog_take(const allblue_pairing_dialog_t *, allblue_pairing_prompt_t **);
int32_t allblue_pairing_dialog_reply(const allblue_pairing_dialog_t *, uint64_t, int32_t, const char *);
void allblue_pairing_prompt_free(allblue_pairing_prompt_t *);
void allblue_pairing_dialog_cancel(const allblue_pairing_dialog_t *);
void allblue_pairing_dialog_free(allblue_pairing_dialog_t *);
""")
