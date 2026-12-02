#ifndef ALLBLUE_H
#define ALLBLUE_H

#include <stddef.h>
#include <stdint.h>
#define ALLBLUE_ABI_VERSION 1u

/* ABI v1 ownership and threading:
 * Initialize option structs, including struct_size = sizeof(options).
 * Keep handles live until concurrent operations return. Release each owned handle once.
 * Callback data and device fields are borrowed only during synchronous callbacks.
 * Callbacks can run concurrently on driver threads; synchronize shared user_data.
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
} allblue_status_t;

/* Unified Transport Selector (1-to-1 with allblue_core::Transport) */
typedef enum allblue_transport_t {
    ALLBLUE_TRANSPORT_ALL     = 0,
    ALLBLUE_TRANSPORT_BLE     = 1,
    ALLBLUE_TRANSPORT_CLASSIC = 2,
    ALLBLUE_TRANSPORT_USB     = 3,
    ALLBLUE_TRANSPORT_SERIAL  = 4,
} allblue_transport_t;

/* Connection Lifecycle States */
typedef enum allblue_conn_state_t {
    ALLBLUE_STATE_CONNECTING    = 0,
    ALLBLUE_STATE_CONNECTED     = 1,
    ALLBLUE_STATE_DISCONNECTING = 2,
    ALLBLUE_STATE_DISCONNECTED  = 3,
} allblue_conn_state_t;

/* Unified Pluggable Write & Flow-Control Modes (1-to-1 with WriteMode; 4..999 reserved for future built-ins) */
typedef enum allblue_write_mode_t {
    ALLBLUE_WRITE_DEFAULT       = 0,    /* Uses channel's configured write_mode */
    ALLBLUE_WRITE_SINGLE_PACKET = 1,    /* 1-call-to-1-packet passthrough; no automatic slicing */
    ALLBLUE_WRITE_CHUNKED       = 2,    /* Automatic dynamic MTU slicing + OS backpressure */
    ALLBLUE_WRITE_IVT_FF03      = 3,    /* Built-in IVT FF03 credit (0x01) & LE u16 MTU (0x02) protocol */
    ALLBLUE_WRITE_CUSTOM_FLOW   = 1000, /* User-defined flow-control protocol via allblue_custom_flow_t */
} allblue_write_mode_t;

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

typedef allblue_conn_state_t allblue_state_t;


typedef struct allblue_channel allblue_channel;

typedef struct allblue_discover_watcher allblue_discover_watcher;

typedef struct allblue_discoverer allblue_discoverer;

typedef struct allblue_watcher allblue_watcher;

typedef struct allblue_channel allblue_channel_t;

typedef void (*allblue_flow_parse_fn)(const uint8_t*, size_t, int32_t*, int32_t*, void*);

typedef struct allblue_custom_flow_t {
  uint32_t struct_size;
  uint32_t initial_credits;
  uint32_t initial_mtu;
  allblue_flow_parse_fn parse_fn;
  void *user_data;
} allblue_custom_flow_t;

/**
 * Owned by the custom driver after on_bind_sink. Release once with allblue_custom_sink_free.
 */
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
  /**
   * Zero uses the backend default, positive enables detach, negative disables it.
   */
  int8_t detach_kernel_driver;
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

typedef void (*allblue_watch_state_fn)(int32_t, void*);

typedef struct allblue_watcher allblue_watcher_t;

#ifdef __cplusplus
extern "C" {
#endif // __cplusplus

uint32_t allblue_abi_version(void);

const char *allblue_version_string(void);

/**
 * Borrowed diagnostic for the last failure on this thread. Copy before the next ABI call.
 */
const char *allblue_last_error_message(void);

allblue_status_t allblue_channel_set_custom_flow(allblue_channel_t *ch,
                                                 const struct allblue_custom_flow_t *flow);

allblue_status_t allblue_channel_write(allblue_channel_t *ch,
                                       const uint8_t *data,
                                       size_t len,
                                       int32_t write_mode);

/**
 * Writes the confirmed prefix length to out_written on success and failure.
 */
allblue_status_t allblue_channel_write_report(allblue_channel_t *ch,
                                              const uint8_t *data,
                                              size_t len,
                                              int32_t write_mode,
                                              size_t *out_written);

/**
 * Output buffers must be exclusively writable for the call. Only the returned prefix is meaningful.
 */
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

/**
 * Free once, after concurrent channel operations return. Close may run concurrently with I/O.
 */
void allblue_channel_free(allblue_channel_t *ch);

/**
 * On bind the driver receives ownership of a sink and must free it exactly once.
 * The vtable is copied. Its context must be thread-safe and live until destroy.
 */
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

/**
 * Release the unmodified array with its original count. NULL is accepted.
 */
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

/**
 * Packet callback data and canonical UUID strings are borrowed until the callback returns.
 * Both UUIDs are NULL for packets without a BLE source. Unregister using allblue_channel_unwatch.
 */
allblue_status_t allblue_channel_watch_packets(allblue_channel_t *ch,
                                               allblue_packet_watcher_t cb,
                                               void *user_data,
                                               uint64_t *out_watch_id);

allblue_status_t allblue_channel_watch_state(allblue_channel_t *ch,
                                             allblue_watch_state_fn cb,
                                             void *user_data,
                                             uint64_t *out_watch_id);

/**
 * External unwatch drains callbacks. Self-unwatch permits the active callback stack to unwind.
 */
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

#ifdef __cplusplus
}  // extern "C"
#endif  // __cplusplus

#endif  /* ALLBLUE_H */
