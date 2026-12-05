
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

// Opaque subscription independent of the session handle's lifetime.
typedef struct allblue_wifi_state_watch_t allblue_wifi_state_watch_t;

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
