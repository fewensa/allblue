#ifndef ALLBLUE_H
#define ALLBLUE_H

#include <stddef.h>
#include <stdint.h>
#define ALLBLUE_ABI_VERSION 1u

/* ABI v1 ownership and threading:
 * Initialize option structs, including struct_size = sizeof(options).
 * Keep handles live until concurrent operations return. Release each owned handle once.
 * Callback data and device fields are borrowed only until the callback returns.
 * Callbacks can run concurrently on library threads; synchronize shared user_data.
 * External unregister/close drains callbacks. When cancelling inside a callback,
 * keep its context alive until active callback invocations have returned.
 * Doorbells carry no borrowed buffers. Drain their own queue until empty.
 * Snapshot and try_next arrays belong to the caller; return the original pointer
 * and count to allblue_devices_free (count = 1 for try_next).
 */

/* Canonical Status Codes (1-to-1 with allblue_core::ErrorCode) */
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

/* Unified Transport Selector (1-to-1 with allblue_core::Transport) */
typedef enum allblue_transport_t {
    ALLBLUE_TRANSPORT_ALL     = 0,
    ALLBLUE_TRANSPORT_BLE     = 1,
    ALLBLUE_TRANSPORT_CLASSIC = 2,
    ALLBLUE_TRANSPORT_USB     = 3,
    ALLBLUE_TRANSPORT_SERIAL  = 4,
    ALLBLUE_TRANSPORT_NET     = 5,
} allblue_transport_t;

typedef enum allblue_access_operation_t {
    ALLBLUE_ACCESS_DISCOVER = 1, ALLBLUE_ACCESS_OPEN = 2, ALLBLUE_ACCESS_SELECT = 3, ALLBLUE_ACCESS_PAIR = 4,
} allblue_access_operation_t;
typedef enum allblue_access_state_t {
    ALLBLUE_ACCESS_READY = 0, ALLBLUE_ACCESS_PERMISSION_NEEDED = 1, ALLBLUE_ACCESS_SELECTION_NEEDED = 2,
    ALLBLUE_ACCESS_PAIRING_NEEDED = 3, ALLBLUE_ACCESS_POWERED_OFF = 4, ALLBLUE_ACCESS_DENIED = 5,
    ALLBLUE_ACCESS_UNSUPPORTED = 6, ALLBLUE_ACCESS_REQUIRES_OPERATION = 7, ALLBLUE_ACCESS_UNKNOWN = 8,
    ALLBLUE_ACCESS_CANCELLED = 9, ALLBLUE_ACCESS_TIMEOUT = 10, ALLBLUE_ACCESS_MISSING_CONFIGURATION = 11,
    ALLBLUE_ACCESS_UNAVAILABLE = 12,
} allblue_access_state_t;

/* Connection Lifecycle States */
typedef enum allblue_conn_state_t {
    ALLBLUE_STATE_CONNECTING    = 0,
    ALLBLUE_STATE_CONNECTED     = 1,
    ALLBLUE_STATE_DISCONNECTING = 2,
    ALLBLUE_STATE_DISCONNECTED  = 3,
} allblue_conn_state_t;

/* Zero until disconnected. The first terminal cause is retained through close. */
typedef enum allblue_disconnect_kind_t {
    ALLBLUE_DISCONNECT_NONE = 0,
    ALLBLUE_DISCONNECT_LOCAL_CLOSE = 1,
    ALLBLUE_DISCONNECT_DEVICE_REMOVED = 2,
    ALLBLUE_DISCONNECT_BLUETOOTH_LINK_LOST = 3,
    ALLBLUE_DISCONNECT_NETWORK_LOST = 4,
    ALLBLUE_DISCONNECT_PEER_CLOSED = 5,
    ALLBLUE_DISCONNECT_TRANSPORT_ERROR = 6,
    ALLBLUE_DISCONNECT_UNKNOWN = 7,
} allblue_disconnect_kind_t;

/* Unified Pluggable Write & Flow-Control Modes (1-to-1 with WriteMode; 4..999 reserved for future built-ins) */
typedef enum allblue_write_mode_t {
    ALLBLUE_WRITE_DEFAULT       = 0,    /* Uses channel's configured write_mode */
    ALLBLUE_WRITE_SINGLE_PACKET = 1,    /* 1-call-to-1-packet passthrough; no automatic slicing */
    ALLBLUE_WRITE_CHUNKED       = 2,    /* Automatic dynamic MTU slicing + OS backpressure */
    ALLBLUE_WRITE_IVT_FF03      = 3,    /* Built-in IVT FF03 credit (0x01) & LE u16 MTU (0x02) protocol */
    ALLBLUE_WRITE_CUSTOM_FLOW   = 1000, /* User-defined flow-control protocol via allblue_custom_flow_t */
} allblue_write_mode_t;

typedef enum allblue_driver_ownership_t {
    ALLBLUE_DRIVER_BORROWED = 0, ALLBLUE_DRIVER_TRANSFERRED = 1,
} allblue_driver_ownership_t;
typedef enum allblue_driver_framing_t {
    ALLBLUE_DRIVER_STREAM = 0, ALLBLUE_DRIVER_DATAGRAM = 1,
} allblue_driver_framing_t;
typedef enum allblue_write_outcome_t {
    ALLBLUE_WRITE_SUCCESS = 0, ALLBLUE_WRITE_FAILURE = 1, ALLBLUE_WRITE_CANCELLED = 2,
} allblue_write_outcome_t;
typedef enum allblue_write_confirmation_t {
    ALLBLUE_WRITE_DRIVER_ACCEPTED = 0, ALLBLUE_WRITE_OS_ACCEPTED = 1, ALLBLUE_WRITE_PEER_ACKNOWLEDGED = 2,
} allblue_write_confirmation_t;

/* BLE GATT Preset Profiles (3..999 reserved for future built-in GATT profiles) */
typedef enum allblue_ble_profile_t {
    ALLBLUE_BLE_PROFILE_AUTO     = 0,
    ALLBLUE_BLE_PROFILE_IVT_FF00 = 1,
    ALLBLUE_BLE_PROFILE_FSC_UART = 2,
    ALLBLUE_BLE_PROFILE_CUSTOM   = 1000,
} allblue_ble_profile_t;

/* USB Driver Backends */
typedef enum allblue_usb_backend_t {
    ALLBLUE_USB_BACKEND_AUTO     = 0,
    ALLBLUE_USB_BACKEND_USBPRINT = 1,
    ALLBLUE_USB_BACKEND_WINUSB   = 2,
    ALLBLUE_USB_BACKEND_LIBUSB   = 3,
} allblue_usb_backend_t;

typedef enum allblue_packet_kind_t { ALLBLUE_PACKET_DATA, ALLBLUE_PACKET_FLOW_CONTROL } allblue_packet_kind_t;
typedef enum allblue_wifi_security_t {
    ALLBLUE_WIFI_SECURITY_OPEN = 0,
    ALLBLUE_WIFI_SECURITY_WPA2_PERSONAL = 1,
    ALLBLUE_WIFI_SECURITY_WPA3_PERSONAL = 2,
    ALLBLUE_WIFI_SECURITY_UNSUPPORTED = 3,
} allblue_wifi_security_t;
typedef enum allblue_wifi_band_t { ALLBLUE_WIFI_BAND_UNKNOWN, ALLBLUE_WIFI_BAND_2GHZ, ALLBLUE_WIFI_BAND_5GHZ, ALLBLUE_WIFI_BAND_6GHZ } allblue_wifi_band_t;
typedef enum allblue_overflow_policy_t { ALLBLUE_OVERFLOW_DEFAULT, ALLBLUE_OVERFLOW_BLOCK, ALLBLUE_OVERFLOW_DROP_OLDEST, ALLBLUE_OVERFLOW_DROP_NEWEST } allblue_overflow_policy_t;
typedef enum allblue_ble_service_order_t { ALLBLUE_BLE_AUTO_ORDER, ALLBLUE_BLE_DECLARATION_ORDER } allblue_ble_service_order_t;
typedef enum allblue_usb_zlp_t { ALLBLUE_USB_ZLP_IGNORE, ALLBLUE_USB_ZLP_EMIT_EMPTY, ALLBLUE_USB_ZLP_CLOSE } allblue_usb_zlp_t;

typedef allblue_conn_state_t allblue_state_t;


typedef struct allblue_accessory_watcher allblue_accessory_watcher;

typedef struct allblue_discovery_state_watcher allblue_discovery_state_watcher;

typedef struct allblue_channel allblue_channel;

typedef struct allblue_discover_watcher allblue_discover_watcher;

typedef struct allblue_discoverer allblue_discoverer;

typedef struct allblue_ble_observer allblue_ble_observer;

typedef struct allblue_prepared_write allblue_prepared_write;

// Opaque owned process-network lease.
typedef struct allblue_process_network_lease_t allblue_process_network_lease_t;

typedef struct allblue_usb_hotplug allblue_usb_hotplug;

typedef struct allblue_watcher allblue_watcher;

typedef struct allblue_wifi_cancellation_t allblue_wifi_cancellation_t;

// Opaque owned radio association.
typedef struct allblue_wifi_session_t allblue_wifi_session_t;

typedef struct allblue_access_result_t allblue_access_result_t;

typedef struct allblue_open_control_t allblue_open_control_t;

typedef struct allblue_pairing_dialog_t allblue_pairing_dialog_t;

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

typedef struct allblue_discovery_state_watcher allblue_discovery_state_watcher_t;

typedef struct allblue_channel allblue_channel_t;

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

typedef void (*allblue_flow_parse_fn)(const uint8_t*, size_t, int32_t*, int32_t*, void*);

typedef struct allblue_custom_flow_t {
  uint32_t struct_size;
  uint32_t initial_credits;
  uint32_t initial_mtu;
  allblue_flow_parse_fn parse_fn;
  void *user_data;
} allblue_custom_flow_t;

typedef void (*allblue_write_submitted_fn)(void*);

typedef struct allblue_write_report_t {
  uint32_t struct_size;
  int32_t outcome;
  int32_t confirmation;
  allblue_status_t status;
  size_t confirmed_bytes;
  // SIZE_MAX when unobservable.
  size_t submitted_unknown_bytes;
  // Suffix known never to have been submitted.
  size_t unsubmitted_bytes;
  uint8_t observes_submission;
} allblue_write_report_t;

typedef struct allblue_prepared_write allblue_prepared_write_t;

// Owned by the custom driver after on_bind_sink. Release once with allblue_custom_sink_free.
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

// The context and its two callbacks are borrowed during one write_packet call.
typedef struct allblue_custom_write_t {
  uint32_t struct_size;
  void *context;
  uint8_t (*is_cancelled)(void*);
  void (*submitted)(void*);
} allblue_custom_write_t;

// Optional GATT operations on an external connection. All callbacks borrow
// driver_ctx. read_value receives canonical UUIDs (service may be NULL) and
// a 512-byte ATT value buffer; write the length only after one successful read.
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
  // NULL for an ordinary byte driver. Both tables are copied before attach.
  const struct allblue_custom_gatt_t *gatt;
} allblue_custom_driver_v2_t;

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

typedef struct allblue_usb_interface_t {
  uint8_t number;
  uint8_t alternate_setting;
  uint8_t class_code;
  uint8_t subclass_code;
  uint8_t protocol_code;
  uint8_t endpoint_count;
} allblue_usb_interface_t;

typedef uint8_t (*allblue_device_filter_fn)(const struct allblue_device_t*, void*);

typedef void (*allblue_discover_fn)(const struct allblue_device_t*, void*);

typedef struct allblue_discoverer allblue_discoverer_t;

typedef void (*allblue_doorbell_fn)(void*);

typedef struct allblue_discover_watcher allblue_discover_watcher_t;

// A caller-owned snapshot. Empty IP and zero port indicate an unobserved endpoint.
// IPv6 scope IDs are reported separately from the numeric address.
typedef struct allblue_net_info_t {
  char local_ip[46];
  char remote_ip[46];
  uint16_t local_port;
  uint16_t remote_port;
  uint32_t local_scope_id;
  uint32_t remote_scope_id;
} allblue_net_info_t;

typedef struct allblue_network_binding_t {
  const char *interface_name;
  uint32_t interface_index;
  const char *local_ip;
  uint64_t network_handle;
} allblue_network_binding_t;

typedef struct allblue_txt_record_t {
  const char *key;
  const uint8_t *value;
  size_t length;
} allblue_txt_record_t;

typedef struct allblue_net_detail_t {
  const char *host;
  uint16_t port;
  // 0 = TCP, 1 = UDP.
  int32_t protocol;
  struct allblue_network_binding_t bind;
  const char *hostname;
  const char *service_type;
  const struct allblue_txt_record_t *txt_records;
  size_t txt_count;
  const uint8_t *raw_probe_response;
  size_t raw_probe_length;
} allblue_net_detail_t;

typedef struct allblue_wifi_config_t {
  uint32_t struct_size;
  const char *ssid;
  uint8_t match_prefix;
  // A zero-initialized configuration requests a temporary association.
  uint8_t persistent;
  // An allblue_wifi_security_t value. Unsupported networks cannot be joined.
  int32_t security;
  const char *passphrase;
  uint32_t timeout_ms;
  const struct allblue_wifi_cancellation_t *cancellation;
} allblue_wifi_config_t;

typedef struct allblue_tcp_endpoint_t {
  uint32_t struct_size;
  const char *host;
  uint16_t port;
  // Zero selects TCP_NODELAY; set to one to enable Nagle's algorithm.
  uint8_t enable_nagle;
  uint8_t disable_keepalive;
  uint32_t connect_timeout_ms;
  uint32_t keepalive_idle_secs;
  uint32_t keepalive_interval_secs;
  uint32_t keepalive_retries;
  size_t recv_buffer_size;
  size_t send_buffer_size;
  const struct allblue_network_binding_t *bind;
  size_t read_buffer_capacity;
  size_t overflow_policy;
  const struct allblue_wifi_config_t *wifi;
} allblue_tcp_endpoint_t;

typedef struct allblue_udp_endpoint_t {
  uint32_t struct_size;
  const char *remote_host;
  uint16_t remote_port;
  uint16_t local_port;
  uint16_t max_datagram_size;
  uint8_t broadcast;
  const char *multicast_group;
  const struct allblue_network_binding_t *bind;
  const struct allblue_wifi_config_t *wifi;
} allblue_udp_endpoint_t;

typedef struct allblue_udp_probe_t {
  // 0 = interface broadcast, 1 = global broadcast, 2 = multicast, 3 = unicast,
  // 4 = directed broadcast, 5 = host sweep. For 4 and 5, host is an explicit IPv4 CIDR.
  int32_t target;
  const char *host;
  uint16_t port;
  uint16_t response_port;
  uint32_t interval_ms;
  const uint8_t *payload;
  size_t payload_len;
} allblue_udp_probe_t;

typedef struct allblue_net_candidate_t {
  const char *host;
  uint16_t port;
} allblue_net_candidate_t;

typedef struct allblue_udp_schedule_t {
  uint32_t start_after_ms;
  // Required for target 5, in the range 1 through 254.
  uint16_t max_hosts;
} allblue_udp_schedule_t;

typedef uint8_t (*allblue_net_filter_fn)(const struct allblue_net_detail_t*, void*);

typedef void (*allblue_net_finished_fn)(int32_t, const char*, void*);

typedef struct allblue_net_discovery_options_t {
  uint32_t struct_size;
  const struct allblue_network_binding_t *bind;
  const struct allblue_udp_probe_t *udp_probes;
  size_t udp_probe_count;
  const char *const *mdns_service_types;
  size_t mdns_service_count;
  const struct allblue_net_candidate_t *tcp_candidates;
  size_t tcp_candidate_count;
  // Optional numeric host:port overriding the standard multicast DNS destination.
  const char *mdns_destination;
  // Zero deduplicates responses. Set to one to receive identical UDP beacons.
  uint8_t repeat_responses;
  // Optional parallel array with udp_probe_count entries. Legacy probe stride stays unchanged.
  const struct allblue_udp_schedule_t *udp_schedules;
  // Called before on_device. Only accepted UDP probes affect stop-on-first-match.
  allblue_net_filter_fn filter;
  // Natural completion (status 0) or observed asynchronous error. Message borrowed during callback.
  allblue_net_finished_fn on_finished;
  uint8_t stop_udp_on_first_match;
  // Set when the language filters later, then call allblue_net_accept_udp after a match.
  uint8_t defer_udp_match;
} allblue_net_discovery_options_t;

typedef void (*allblue_net_device_fn)(const struct allblue_net_detail_t*, void*);

// One up IPv4 interface address; multiple addresses on one interface yield multiple rows.
typedef struct allblue_net_interface_t {
  struct allblue_network_binding_t bind;
  uint8_t prefix_len;
  // 0 unknown, 1 Wi-Fi, 2 Ethernet, 3 cellular, 4 loopback, 5 tunnel.
  int32_t kind;
} allblue_net_interface_t;

typedef void (*allblue_net_interface_fn)(const struct allblue_net_interface_t*, void*);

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
  const struct allblue_ble_profile_candidate_t *profile_candidates;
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

typedef struct allblue_endpoint_t {
  uint32_t struct_size;
  // BLE=1, Classic=2, USB=3, Serial=4, TCP=5, UDP=6.
  int32_t kind;
  // Borrowed typed open options matching kind.
  const void *options;
} allblue_endpoint_t;

typedef struct allblue_open_options_t {
  uint32_t struct_size;
  uint8_t interactive;
  // Optional borrowed control started before access. May be cancelled concurrently.
  const struct allblue_open_control_t *control;
} allblue_open_options_t;

// Kinds: 1 request PIN, 2 confirm (passkey -1 if absent), 3 display PIN.
// Return 0 reject, 1 accept, 2 PIN (NUL-terminated UTF-8 in pin_out), -4 timeout, or -11 cancel.
// All pointers are borrowed for this single callback only.
typedef int32_t (*allblue_pairing_challenge_fn)(int32_t kind, const char *device_id, const char *display_pin, int32_t passkey_or_minus_one, char *pin_out, size_t pin_capacity, void *user_data);

typedef struct allblue_access_request_t {
  uint32_t struct_size;
  int32_t operation;
  // Discovery transport selector. Ignored for target-bearing operations.
  int32_t transport;
  const struct allblue_endpoint_t *endpoint;
  const struct allblue_open_control_t *control;
  // Optional per-request handler, used only for interactive Classic pairing.
  allblue_pairing_challenge_fn challenge;
  void *user_data;
} allblue_access_request_t;

typedef struct allblue_pairing_prompt_t {
  uint64_t ticket;
  int32_t kind;
  int32_t passkey_or_minus_one;
  const char *device_id;
  const char *display_pin;
} allblue_pairing_prompt_t;

typedef struct allblue_open_retry_t {
  uint32_t struct_size;
  uint32_t max_attempts;
  uint32_t delay_ms;
  uint32_t timeout_ms;
} allblue_open_retry_t;

#if defined(__APPLE__)
typedef void (*allblue_corebluetooth_discover_fn)(const struct allblue_device_t*, void*, void*, void*);
#endif

typedef struct allblue_usb_hotplug allblue_usb_hotplug_t;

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

typedef struct allblue_wifi_radio_t {
  const char *bssid;
  int16_t rssi_dbm;
  uint8_t has_rssi;
  uint8_t band;
  uint32_t frequency_mhz;
  uint64_t seen_timestamp_ms;
  uint8_t has_timestamp;
} allblue_wifi_radio_t;

typedef struct allblue_wifi_access_point_t {
  const char *ssid;
  int32_t security;
} allblue_wifi_access_point_t;

typedef struct allblue_wifi_info_t {
  const char *ssid;
  uint8_t prefix_len;
  const char *gateway_ip;
  struct allblue_network_binding_t bind;
} allblue_wifi_info_t;

typedef void (*allblue_wifi_scan_fn)(const struct allblue_wifi_access_point_t*, void*);

typedef void (*allblue_wifi_info_fn)(const struct allblue_wifi_info_t*, void*);

#ifdef __cplusplus
extern "C" {
#endif // __cplusplus

// Call off the main thread. A successful picker requires refreshing connected devices.
allblue_status_t allblue_classic_show_accessory_picker(uint32_t timeout_ms);

// Register for subsequent ExternalAccessory attachment and removal events.
allblue_status_t allblue_classic_watch_accessories(struct allblue_accessory_watcher **out);

// Poll (wait=0) or block. Empty or stopped returns a null device. Free a returned
// device using allblue_devices_free(device, 1). Attached=0 identifies a removal.
allblue_status_t allblue_classic_accessory_next(const struct allblue_accessory_watcher *observer, uint8_t wait, uint8_t *attached, struct allblue_device_t **device);

// Unregister and wake a reader; the handle remains owned by the caller.
void allblue_classic_accessory_stop(const struct allblue_accessory_watcher *observer);

// Free once all concurrent calls have returned.
void allblue_classic_accessory_free(struct allblue_accessory_watcher *observer);

allblue_status_t allblue_is_discovering(int32_t transport, uint8_t *out);

// The first read yields the current state. Later reads return each transition.
allblue_status_t allblue_watch_discovery_state(int32_t transport, allblue_discovery_state_watcher_t **out);

// Set wait to zero to poll. Returns -1 in out_state if closed or no state is ready.
allblue_status_t allblue_discovery_state_next(const allblue_discovery_state_watcher_t *watcher, uint8_t wait, int32_t *out_state);

// Stop observation and wake any concurrent reader.
void allblue_discovery_state_stop(const allblue_discovery_state_watcher_t *watcher);

// Free once, after all readers and stop calls have returned.
void allblue_discovery_state_free(allblue_discovery_state_watcher_t *watcher);

// Passive snapshot: 0 unknown, 1 on, 2 off, 3 unauthorized, 4 unsupported.
allblue_status_t allblue_ble_adapter_state(int32_t *out);

// Snapshot of the live BLE connection. Zero marks an unavailable limit.
allblue_status_t allblue_ble_mtu(const allblue_channel_t *ch, struct allblue_ble_mtu_t *out);

allblue_status_t allblue_ble_profile_info(const allblue_channel_t *ch, struct allblue_ble_profile_info_t *out);

allblue_status_t allblue_ble_watch_adapter_state(allblue_ble_observer_t **out);

allblue_status_t allblue_ble_watch_mtu(const allblue_channel_t *ch, allblue_ble_observer_t **out);

allblue_status_t allblue_ble_adapter_state_next(const allblue_ble_observer_t *w, uint32_t timeout_ms, int32_t *out);

allblue_status_t allblue_ble_mtu_next(const allblue_ble_observer_t *w, uint32_t timeout_ms, struct allblue_ble_mtu_t *out);

// Cancel across threads. Wait for in-flight next calls to return before freeing.
void allblue_ble_observer_cancel(const allblue_ble_observer_t *w);

void allblue_ble_observer_free(allblue_ble_observer_t *w);

uint32_t allblue_abi_version(void);

const char *allblue_version_string(void);

// Borrowed diagnostic for the last failure on this thread. Copy before the next ABI call.
const char *allblue_last_error_message(void);

allblue_status_t allblue_channel_set_custom_flow(allblue_channel_t *ch, const struct allblue_custom_flow_t *flow);

allblue_status_t allblue_channel_write(allblue_channel_t *ch, const uint8_t *data, size_t len, int32_t write_mode);

// Writes the confirmed prefix length to out_written on success and failure.
allblue_status_t allblue_channel_write_report(allblue_channel_t *ch, const uint8_t *data, size_t len, int32_t write_mode, size_t *out_written);

// Initialize out->struct_size before calling. On OK, inspect out->status and outcome,
// including operational failure or cancellation. Copy any diagnostic on this thread.
// A submitted callback runs at most once during this call, after full payload submission.
allblue_status_t allblue_channel_write_report_v2(allblue_channel_t *ch, const uint8_t *data, size_t len, int32_t write_mode, allblue_write_submitted_fn submitted, void *user_data, struct allblue_write_report_t *out);

// Admit a write synchronously before scheduling it on a worker. The caller owns
// the ticket until allblue_prepared_write_free and may discard it without execution.
allblue_status_t allblue_channel_prepare_write(const allblue_channel_t *ch, allblue_prepared_write_t **out);

// Execute the admitted write once. The result layout and callback contract match
// allblue_channel_write_report_v2. Free the ticket after execution.
allblue_status_t allblue_prepared_write_report(const allblue_prepared_write_t *prepared, const uint8_t *data, size_t len, int32_t write_mode, allblue_write_submitted_fn submitted, void *user_data, struct allblue_write_report_t *out);

// Execute a prepared channel ticket on a characteristic in the selected BLE service.
// response is -1 for automatic, 0 for without response, or 1 for with response.
// Initialize out->struct_size and free the one-use ticket after the call.
allblue_status_t allblue_ble_prepared_write_report(const allblue_prepared_write_t *prepared, const char *characteristic, int32_t response, int32_t write_mode, const uint8_t *data, size_t len, allblue_write_submitted_fn submitted, void *user_data, struct allblue_write_report_t *out);

void allblue_prepared_write_free(allblue_prepared_write_t *ticket);

allblue_status_t allblue_channel_cancel_writes(allblue_channel_t *ch);

// Output buffers must be exclusively writable for the call. Only the returned prefix is meaningful.
allblue_status_t allblue_channel_read(allblue_channel_t *ch, uint8_t *buf, size_t cap, uint32_t timeout_ms, size_t *out_read);

allblue_status_t allblue_channel_read_exact(allblue_channel_t *ch, uint8_t *buf, size_t len, uint32_t timeout_ms);

allblue_status_t allblue_channel_try_read(allblue_channel_t *ch, uint8_t *buf, size_t cap, size_t *out_read);

allblue_status_t allblue_channel_clear_read_buffer(allblue_channel_t *ch);

int32_t allblue_channel_state(const allblue_channel_t *ch);

// Read the stable kind; use allblue_channel_disconnect_diagnostic for optional diagnostics.
allblue_status_t allblue_channel_disconnect_reason(const allblue_channel_t *ch, int32_t *out_kind);

// Returns the optional backend diagnostic, recording its message for this thread.
allblue_status_t allblue_channel_disconnect_diagnostic(const allblue_channel_t *ch);

size_t allblue_channel_max_packet_size(const allblue_channel_t *ch);

allblue_status_t allblue_channel_close(allblue_channel_t *ch);

// Free once, after concurrent channel operations return. Close may run concurrently with I/O.
void allblue_channel_free(allblue_channel_t *ch);

// Read one GATT value using UTF-8 UUID strings. On PACKET_TOO_BIG, out_read gives
// the required capacity. A subsequent call performs a new read.
allblue_status_t allblue_ble_read_characteristic(allblue_channel_t *ch, const char *service_uuid, const char *characteristic_uuid, uint8_t *buf, size_t cap, uint32_t timeout_ms, size_t *out_read);

// Inspect the terminal cause. Returns OK after a graceful close or while open.
allblue_status_t allblue_channel_terminal_error(const allblue_channel_t *ch);

// On bind the driver receives ownership of a sink and must free it exactly once.
// The vtable is copied. Its context must be thread-safe and live until destroy.
allblue_status_t allblue_open_custom(const struct allblue_custom_driver_vtable_t *vtable, size_t ring_capacity, int32_t write_mode, allblue_channel_t **out_ch);

void allblue_custom_sink_push_data(const allblue_custom_sink_t *p, const uint8_t *data, size_t len);

void allblue_custom_sink_push_flow_control(const allblue_custom_sink_t *p, const uint8_t *data, size_t len);

void allblue_custom_sink_notify_write_ready(const allblue_custom_sink_t *p);

// Report the observed terminal event. Further reports and local close preserve the first cause.
allblue_status_t allblue_custom_sink_disconnect(const allblue_custom_sink_t *p, int32_t kind);

void allblue_custom_sink_notify_state(const allblue_custom_sink_t *p, int32_t state);

void allblue_custom_sink_free(allblue_custom_sink_t *p);

// Open an externally managed driver. All validation precedes ownership acceptance.
// From attach onward, detach runs exactly once (including partial failure). The
// driver owns the sink until callback drain and frees it with allblue_custom_sink_free.
// Transferred ownership also calls close once. Destroy releases the bridge context.
allblue_status_t allblue_open_custom_v2(const struct allblue_custom_driver_v2_t *vtable, int32_t ownership, size_t ring_capacity, int32_t write_mode, allblue_channel_t **out_ch);

// Release the unmodified array with its original count. NULL is accepted.
void allblue_devices_free(struct allblue_device_t *p, size_t count);

// Query an unmodified discovery record. All returned pointers borrow the device.
allblue_status_t allblue_device_ble_metadata(const struct allblue_device_t *device, struct allblue_ble_metadata_t *out);

// Read one service-data record. UUID is UTF-8 of uuid_len bytes. All pointers borrow device.
allblue_status_t allblue_device_ble_service_data(const struct allblue_device_t *device, size_t index, struct allblue_ble_service_data_t *out);

// Query a library-owned BLE device. Returned fields borrow its discovery record.
allblue_status_t allblue_device_ble_advertisement(const struct allblue_device_t *device, struct allblue_ble_advertisement_t *out);

// Borrow one manufacturer frame in advertisement order, including repeated company IDs.
allblue_status_t allblue_device_ble_manufacturer_record(const struct allblue_device_t *device, size_t index, struct allblue_ble_manufacturer_record_t *out);

// Borrow USB interface descriptors for the lifetime of an unmodified discovery record.
// The record's path field carries the optional Android device name.
allblue_status_t allblue_device_usb_interfaces(const struct allblue_device_t *device, const struct allblue_usb_interface_t **descriptors, size_t *count);

allblue_status_t allblue_devices(int32_t transport, allblue_device_filter_fn filter, void *user_data, struct allblue_device_t **out_devices, size_t *out_count);

allblue_status_t allblue_discover(int32_t transport, allblue_device_filter_fn filter, allblue_discover_fn on_device, void *user_data, allblue_discoverer_t **out_discoverer);

// Start discovery with optional user-initiated access preparation.
allblue_status_t allblue_discover_with_options(int32_t transport, uint8_t interactive, allblue_device_filter_fn filter, allblue_discover_fn on_device, void *user_data, allblue_discoverer_t **out_discoverer);

allblue_status_t allblue_discover_classic(uint8_t include_cached, allblue_doorbell_fn complete, allblue_device_filter_fn filter, allblue_discover_fn on_device, void *user_data, allblue_discoverer_t **out_discoverer);

void allblue_discover_stop(allblue_discoverer_t *p);

allblue_status_t allblue_discover_watcher_open(int32_t transport, size_t queue_capacity, allblue_doorbell_fn on_readable, void *user_data, allblue_discover_watcher_t **out_watcher);

// Starts a queued discovery session with optional user-initiated access.
// The optional control must remain live until this function returns.
allblue_status_t allblue_discover_watcher_open_with_access(int32_t transport, size_t queue_capacity, uint8_t interactive, const struct allblue_open_control_t *control, allblue_doorbell_fn on_readable, void *user_data, allblue_discover_watcher_t **out_watcher);

allblue_status_t allblue_discover_watcher_try_next(allblue_discover_watcher_t *watcher, struct allblue_device_t **out_device);

void allblue_discover_watcher_close(allblue_discover_watcher_t *p);

// Copy the observed TCP addresses. The handle can be closed but must still be live.
// Returns UNSUPPORTED for other channel types.
allblue_status_t allblue_channel_net_info(const allblue_channel_t *channel, struct allblue_net_info_t *out);

// Borrow the DNS-SD instance name during an allblue_discover_net callback.
const char *allblue_net_service_instance_name(const struct allblue_net_detail_t *detail);

allblue_status_t allblue_open_tcp(const struct allblue_tcp_endpoint_t *opts, allblue_channel_t **out);

allblue_status_t allblue_open_udp(const struct allblue_udp_endpoint_t *opts, allblue_channel_t **out);

// The callback borrows one detail and its fields for the duration of the invocation.
// Release the resulting scan with allblue_discover_stop.
allblue_status_t allblue_discover_net(const struct allblue_net_discovery_options_t *opts, allblue_net_device_fn on_device, void *user_data, allblue_discoverer_t **out);

// Prepare common host access, then start the configured network discovery operation.
// The optional startup control is borrowed only until this function returns.
allblue_status_t allblue_discover_net_with_access(const struct allblue_net_discovery_options_t *opts, uint8_t interactive, const struct allblue_open_control_t *control, allblue_net_device_fn on_device, void *user_data, allblue_discoverer_t **out);

// Stop this discovery's pending UDP probes after its asynchronous consumer accepted a reply.
// The caller must retain the discoverer for the duration of this call.
allblue_status_t allblue_net_accept_udp(const allblue_discoverer_t *scan);

// Enumerate active IPv4 addresses synchronously. Each row is borrowed during its callback.
allblue_status_t allblue_net_interfaces(allblue_net_interface_fn notify, void *ctx);

// On success the caller owns one lease. Release once after concurrent uses finish.
allblue_status_t allblue_process_network_acquire(const struct allblue_network_binding_t *selected, struct allblue_process_network_lease_t **out);

// Share a confirmed Wi-Fi association and acquire its process-wide route.
allblue_status_t allblue_process_network_acquire_wifi(const struct allblue_wifi_config_t *config, uint8_t interactive, struct allblue_process_network_lease_t **out);

// Release an owned lease. On success it is consumed; on error it remains owned and can be retried.
// Null is accepted.
allblue_status_t allblue_process_network_release(struct allblue_process_network_lease_t *handle);

// Consume an owned handle on destruction, with best-effort route restoration.
// Use release for an explicit, retryable close. Null is accepted.
void allblue_process_network_free(struct allblue_process_network_lease_t *handle);

allblue_status_t allblue_open_ble(const struct allblue_ble_open_opts_t *opts, allblue_channel_t **out_ch);

allblue_status_t allblue_open_classic(const struct allblue_classic_open_opts_t *opts, allblue_channel_t **out_ch);

allblue_status_t allblue_open_usb(const struct allblue_usb_open_opts_t *opts, allblue_channel_t **out_ch);

allblue_status_t allblue_open_serial(const struct allblue_serial_open_opts_t *opts, allblue_channel_t **out_ch);

// Write within the selected service. response is -1 for automatic, 0 for unacknowledged, 1 for acknowledged.
allblue_status_t allblue_ble_write_characteristic(allblue_channel_t *ch, const char *characteristic, int32_t response, int32_t write_mode, const uint8_t *data, size_t len);

// Authorize the exact target once and open it under the same retry/deadline control.
allblue_status_t allblue_open_with_options(const struct allblue_endpoint_t *endpoint, const struct allblue_open_options_t *options, allblue_channel_t **out_ch);

// May request platform interaction. A successful ABI call returns an owned outcome.
allblue_status_t allblue_request_access(const struct allblue_access_request_t *request, struct allblue_access_result_t **out);

// Read the same prerequisites without starting a prompt, picker or pairing request.
allblue_status_t allblue_access_status(const struct allblue_access_request_t *request, struct allblue_access_result_t **out);

int32_t allblue_access_result_status(const struct allblue_access_result_t *result);

// Borrow the prepared descriptor until result_free. Null when there is no ready target.
// Callback contexts supplied in endpoint options retain their usual caller-owned lifetime.
const struct allblue_endpoint_t *allblue_access_result_endpoint(const struct allblue_access_result_t *result);

void allblue_access_result_free(struct allblue_access_result_t *result);

// Allocates one managed pairing dialog with a monotonic timeout.
int32_t allblue_pairing_dialog_new(uint32_t timeout_ms, struct allblue_pairing_dialog_t **out);

// Performs one interactive Classic pairing request. Poll prompts concurrently.
int32_t allblue_request_access_with_pairing_dialog(const struct allblue_access_request_t *request, const struct allblue_pairing_dialog_t *dialog, struct allblue_access_result_t **out);

// Takes one owned prompt, writing null when no new prompt is available.
int32_t allblue_pairing_dialog_take(const struct allblue_pairing_dialog_t *dialog, struct allblue_pairing_prompt_t **out);

// Submits a single reply. Values match the synchronous pairing challenge callback.
int32_t allblue_pairing_dialog_reply(const struct allblue_pairing_dialog_t *dialog, uint64_t ticket, int32_t decision, const char *pin);

void allblue_pairing_prompt_free(struct allblue_pairing_prompt_t *prompt);

// Cancels a running pairing operation and wakes any pending prompt.
void allblue_pairing_dialog_cancel(const struct allblue_pairing_dialog_t *dialog);

// Releases a dialog after all calls borrowing it have returned.
void allblue_pairing_dialog_free(struct allblue_pairing_dialog_t *dialog);

// Start the total deadline before access preparation. Null retry selects one attempt.
allblue_status_t allblue_open_control_new(const struct allblue_open_retry_t *retry, struct allblue_open_control_t **out);

// Remaining budget rounded up to milliseconds, or UINT32_MAX for an unbounded control.
// Returns TIMEOUT or CANCELLED as soon as the control expires or is cancelled.
allblue_status_t allblue_open_control_remaining(const struct allblue_open_control_t *control, uint32_t *remaining_ms);

// May run concurrently with an open or remaining-time query.
void allblue_open_control_cancel(const struct allblue_open_control_t *control);

// Free after all calls using this handle have returned.
void allblue_open_control_free(struct allblue_open_control_t *control);

// Open an authorized target using a control created before access preparation.
// typed_options points to BLE, Classic, USB, serial, TCP or UDP options for kinds 1..6.
allblue_status_t allblue_open_prepared_with_control(int32_t endpoint_kind, const void *typed_options, const struct allblue_open_control_t *control, allblue_channel_t **out);

#if defined(__APPLE__)
// Run discovery on a caller-supplied serial dispatch queue. The callback borrows
// its device, CBPeripheral and advertisement NSDictionary until it returns.
// Retain native objects before storing them. Keep context live until
// allblue_discover_stop returns. Start and stop off the callback queue.
allblue_status_t allblue_corebluetooth_discover(void *queue, allblue_corebluetooth_discover_fn callback, void *context, allblue_discoverer_t **out);
#endif

#if defined(__APPLE__)
// services is an optional NSArray<CBUUID *> borrowed through this call.
allblue_status_t allblue_corebluetooth_discover_filtered(void *queue, void *services, allblue_corebluetooth_discover_fn callback, void *context, allblue_discoverer_t **out);
#endif

#if defined(__APPLE__)
// Share a manager on its actual delegate queue. An existing scan continues after stop.
allblue_status_t allblue_corebluetooth_discover_with_manager(void *queue, void *manager, void *services, allblue_corebluetooth_discover_fn callback, void *context, allblue_discoverer_t **out);
#endif

#if defined(__APPLE__)
// Adopt a powered-on manager and its peripheral on the manager's actual serial queue.
// Existing delegates receive forwarded callbacks and an existing connection is preserved.
// Call open, channel operations and close/free from outside the delegate queue.
allblue_status_t allblue_corebluetooth_open(void *queue, void *manager, void *peripheral, const struct allblue_ble_open_opts_t *opts, allblue_channel_t **out);
#endif

#if defined(__APPLE__)
// Borrow the channel's CBCentralManager and CBPeripheral. Keep the channel open
// during use and synchronize against close. Call from outside the delegate queue.
// Leave delegate and connection management to the channel.
allblue_status_t allblue_corebluetooth_handles(const allblue_channel_t *channel, void **manager, void **peripheral);
#endif

allblue_status_t allblue_usb_watch_hotplug(allblue_usb_hotplug_t **out);

// A timeout returns success and a NULL device; release a returned device with allblue_devices_free(device, 1).
// Kind is 1 for attached, 2 for permission granted, 3 for detached.
allblue_status_t allblue_usb_hotplug_next(const allblue_usb_hotplug_t *watcher, uint32_t timeout_ms, int32_t *kind, struct allblue_device_t **device);

// Release the watcher after all next calls have returned.
void allblue_usb_hotplug_close(allblue_usb_hotplug_t *watcher);

allblue_status_t allblue_channel_watch(allblue_channel_t *ch, allblue_watch_data_fn cb, void *user_data, uint64_t *out_watch_id);

// Legacy data-packet callback. Use allblue_channel_watch_packet_details for tagged flow-control frames.
// Both UUIDs are NULL for packets without a BLE source. Unregister using allblue_channel_unwatch.
allblue_status_t allblue_channel_watch_packets(allblue_channel_t *ch, allblue_packet_watcher_t cb, void *user_data, uint64_t *out_watch_id);

// Packet callbacks include BLE flow-control frames. Data and UUIDs are borrowed until return.
// Both UUIDs are NULL for packets without a BLE source. Unregister using allblue_channel_unwatch.
allblue_status_t allblue_channel_watch_packet_details(allblue_channel_t *ch, allblue_packet_detail_fn cb, void *user_data, uint64_t *out_watch_id);

allblue_status_t allblue_channel_watch_state(allblue_channel_t *ch, allblue_watch_state_fn cb, void *user_data, uint64_t *out_watch_id);

// External unwatch drains callbacks. Self-unwatch permits the active callback stack to unwind.
allblue_status_t allblue_channel_unwatch(allblue_channel_t *ch, uint64_t watch_id);

allblue_status_t allblue_watcher_open(allblue_channel_t *ch, size_t queue_capacity, allblue_doorbell_fn on_readable, void *user_data, allblue_watcher_t **out_watcher);

allblue_status_t allblue_watcher_try_read(allblue_watcher_t *watcher, uint8_t *buf, size_t cap, size_t *out_read);

void allblue_watcher_close(allblue_watcher_t *p);

struct allblue_wifi_cancellation_t *allblue_wifi_cancellation_new(void);

// Signal all joins using this token. Keep the token live through connect and cancel.
void allblue_wifi_cancel(const struct allblue_wifi_cancellation_t *token);

void allblue_wifi_cancellation_free(struct allblue_wifi_cancellation_t *token);

// Borrow radio measurements from the original scan callback pointer until return.
const struct allblue_wifi_radio_t *allblue_wifi_access_point_radio(const struct allblue_wifi_access_point_t *ap);

// Borrow radio measurements from the original link callback pointer until return.
const struct allblue_wifi_radio_t *allblue_wifi_info_radio(const struct allblue_wifi_info_t *info);

// Each access point is borrowed during its synchronous callback.
allblue_status_t allblue_wifi_scan(uint32_t timeout_ms, allblue_wifi_scan_fn callback, void *ctx);

// A successful call with no current network produces no callback.
allblue_status_t allblue_wifi_current(allblue_wifi_info_fn callback, void *ctx);

allblue_status_t allblue_wifi_connect(const struct allblue_wifi_config_t *opts, allblue_wifi_info_fn callback, void *ctx, struct allblue_wifi_session_t **out);

// Consume an owned session. A null handle is accepted.
allblue_status_t allblue_wifi_session_close(struct allblue_wifi_session_t *p);

#ifdef __cplusplus
}  // extern "C"
#endif  // __cplusplus

#endif  /* ALLBLUE_H */
