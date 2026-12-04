#ifndef ALLBLUE_HID_H
#define ALLBLUE_HID_H

#include <stddef.h>
#include <stdint.h>
/* ABI v1. All callbacks may run on library threads. Callback arguments are
 * borrowed until return. Keep handles live until concurrent calls finish.
 * Set struct_size to sizeof(struct) in every input structure.
 * Report IDs are separate from payload bytes, including for ID zero.
 * A zero queue capacity selects 256 reports. Overflow discards the oldest.
 */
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
    ALLBLUE_HID_WRITE_SUCCESS = 0,
    ALLBLUE_HID_WRITE_FAILURE = 1,
    ALLBLUE_HID_WRITE_CANCELLED = 2,
    ALLBLUE_HID_WRITE_DRIVER_ACCEPTED = 0,
    ALLBLUE_HID_WRITE_OS_ACCEPTED = 1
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

typedef struct allblue_hid_prepared_write allblue_hid_prepared_write;

typedef struct allblue_hid_watcher allblue_hid_watcher;

typedef struct allblue_hid_discovery_state_watcher_t allblue_hid_discovery_state_watcher_t;

typedef struct allblue_hid_open_control_t allblue_hid_open_control_t;

typedef int32_t allblue_hid_status_t;

typedef struct allblue_hid_input_sink allblue_hid_input_sink_t;

/**
 * bind receives an owned sink. Return it once with allblue_hid_input_sink_free.
 * The vtable is copied. Its context must be thread-safe and valid until destroy.
 */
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

typedef struct allblue_hid_open_retry_t {
  uint32_t struct_size;
  uint32_t max_attempts;
  uint32_t delay_ms;
  uint32_t timeout_ms;
} allblue_hid_open_retry_t;

typedef struct allblue_hid_prepared_write allblue_hid_prepared_write_t;

typedef void (*allblue_hid_submitted_fn)(void*);

typedef struct allblue_hid_write_report_t {
  uint32_t struct_size;
  int32_t outcome;
  int32_t confirmation;
  allblue_hid_status_t status;
  size_t confirmed_bytes;
  /**
   * SIZE_MAX when the number submitted with uncertain delivery is unobservable.
   */
  size_t submitted_unknown_bytes;
  size_t unsubmitted_bytes;
  uint8_t observes_submission;
} allblue_hid_write_report_t;

typedef void (*allblue_hid_watch_report_fn)(uint8_t, const uint8_t*, size_t, void*);

typedef struct allblue_hid_watcher allblue_hid_watcher_t;

#ifdef __cplusplus
extern "C" {
#endif // __cplusplus

allblue_hid_status_t allblue_hid_is_discovering(uint8_t *active);

/**
 * The first event is the current state. This observer never starts HID discovery.
 */
allblue_hid_status_t allblue_hid_watch_discovery_state(struct allblue_hid_discovery_state_watcher_t **out);

/**
 * State 0 or 1. Returns -1 in the output when stopped or empty without waiting.
 */
allblue_hid_status_t allblue_hid_discovery_state_next(const struct allblue_hid_discovery_state_watcher_t *w,
                                                      uint8_t wait,
                                                      int32_t *state);

/**
 * Wake pending reads before releasing the handle.
 */
void allblue_hid_discovery_state_stop(const struct allblue_hid_discovery_state_watcher_t *w);

/**
 * Free once, after all reads and stops have returned.
 */
void allblue_hid_discovery_state_free(struct allblue_hid_discovery_state_watcher_t *w);

/**
 * Last failure on this thread. Copy before the next HID call on this thread.
 */
const char *allblue_hid_last_error_message(void);

/**
 * Open a custom driver. bind and write_output are required. Feature methods are optional.
 * External close drains active driver calls. destroy runs once after free.
 */
allblue_hid_status_t allblue_hid_open_custom(const struct allblue_hid_custom_vtable_t *vtable,
                                             allblue_hid_device_t **out_dev);

/**
 * Copy one input report into the independent read and watcher queues.
 */
allblue_hid_status_t allblue_hid_input_sink_push(allblue_hid_input_sink_t *sink,
                                                 uint8_t report_id,
                                                 const uint8_t *payload,
                                                 size_t len);

allblue_hid_status_t allblue_hid_input_sink_disconnect(allblue_hid_input_sink_t *sink);

/**
 * Release once after all input pushes have finished.
 */
void allblue_hid_input_sink_free(allblue_hid_input_sink_t *sink);

/**
 * Open an exact UTF-8 device ID or path obtained from discovery.
 */
allblue_hid_status_t allblue_hid_open(const char *device_id_or_path,
                                      allblue_hid_device_t **out_dev);

/**
 * On Android, open a granted USB connection's HID interface. Keep fd valid
 * during this call. The device owns a duplicate until close.
 */
allblue_hid_status_t allblue_hid_open_android_fd(int32_t fd,
                                                 uint8_t interface_number,
                                                 allblue_hid_device_t **out_dev);

/**
 * Close idempotently and wake readers. The handle remains live until free.
 */
allblue_hid_status_t allblue_hid_close(allblue_hid_device_t *dev);

/**
 * Release once after close and after other calls using this handle have returned.
 */
void allblue_hid_free(allblue_hid_device_t *dev);

allblue_hid_status_t allblue_hid_write_output_report(allblue_hid_device_t *dev,
                                                     uint8_t report_id,
                                                     const uint8_t *payload,
                                                     size_t len,
                                                     size_t *out_written);

/**
 * Negative one waits indefinitely, zero polls, and a positive timeout is in milliseconds.
 * A short destination leaves the report queued for retry.
 */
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

/**
 * Start live device notifications. Both callbacks borrow the info.
 */
allblue_hid_status_t allblue_hid_discover(allblue_hid_filter_fn filter,
                                          allblue_hid_discover_fn on_device,
                                          void *user_data,
                                          allblue_hid_discoverer_t **out);

/**
 * Return the terminal provider error, or OK while discovery is healthy.
 */
allblue_hid_status_t allblue_hid_discover_status(const allblue_hid_discoverer_t *p);

/**
 * Release once. External stop waits for active callbacks to return.
 */
void allblue_hid_discover_stop(allblue_hid_discoverer_t *p);

/**
 * Doorbell arguments carry no borrowed data. Drain try_next until it returns NULL.
 */
allblue_hid_status_t allblue_hid_discover_watcher_open(size_t queue_capacity,
                                                       allblue_hid_doorbell_fn on_readable,
                                                       void *user_data,
                                                       allblue_hid_discover_watcher_t **out);

/**
 * Returns NULL when empty. Release each returned device with devices_free(info, 1).
 */
allblue_hid_status_t allblue_hid_discover_watcher_try_next(allblue_hid_discover_watcher_t *p,
                                                           struct allblue_hid_info_t **out);

void allblue_hid_discover_watcher_close(allblue_hid_discover_watcher_t *p);

/**
 * Return an owned snapshot. Filter arguments are borrowed during each call.
 */
allblue_hid_status_t allblue_hid_devices(allblue_hid_filter_fn filter,
                                         void *user_data,
                                         struct allblue_hid_info_t **out_list,
                                         size_t *out_count);

/**
 * Release the original list and its exact count once. NULL is accepted.
 */
void allblue_hid_devices_free(struct allblue_hid_info_t *p, size_t count);

/**
 * Start the deadline before access or device selection. Null retry selects one attempt.
 */
allblue_hid_status_t allblue_hid_open_control_new(const struct allblue_hid_open_retry_t *retry,
                                                  struct allblue_hid_open_control_t **out);

/**
 * Remaining milliseconds rounded up, UINT32_MAX for unbounded, zero on error.
 */
allblue_hid_status_t allblue_hid_open_control_remaining(const struct allblue_hid_open_control_t *control,
                                                        uint32_t *ms);

/**
 * Wake a concurrent open or retry delay.
 */
void allblue_hid_open_control_cancel(const struct allblue_hid_open_control_t *control);

/**
 * Free once all concurrent calls using this handle have returned.
 */
void allblue_hid_open_control_free(struct allblue_hid_open_control_t *control);

/**
 * Select one exact ID or path under the control's budget.
 */
allblue_hid_status_t allblue_hid_open_with_control(const char *key,
                                                   const struct allblue_hid_open_control_t *control,
                                                   allblue_hid_device_t **out);

/**
 * Duplicate an already granted Android USB descriptor before starting the bounded open.
 */
allblue_hid_status_t allblue_hid_open_android_fd_with_control(int32_t fd,
                                                              uint8_t interface_number,
                                                              const struct allblue_hid_open_control_t *control,
                                                              allblue_hid_device_t **out);

/**
 * Admit one output report at API entry. The ticket pins its device and can be
 * discarded without sending a report. It may be executed only once.
 */
allblue_hid_status_t allblue_hid_prepare_output_write(const allblue_hid_device_t *dev,
                                                      allblue_hid_prepared_write_t **out);

/**
 * Send one discrete output report. All counts exclude the report ID and
 * platform padding. A valid call returns OK with the operation status in out.
 * The optional submission callback is borrowed only until this function returns.
 */
allblue_hid_status_t allblue_hid_prepared_output_write_report(const allblue_hid_prepared_write_t *ticket,
                                                              uint8_t report_id,
                                                              const uint8_t *payload,
                                                              size_t len,
                                                              allblue_hid_submitted_fn on_submitted,
                                                              void *ctx,
                                                              struct allblue_hid_write_report_t *out);

void allblue_hid_prepared_write_free(allblue_hid_prepared_write_t *ticket);

/**
 * Cancel admitted output writes. Later tickets and input/feature reports remain independent.
 */
allblue_hid_status_t allblue_hid_cancel_writes(const allblue_hid_device_t *dev);

/**
 * Register an independent input subscription. Payload storage is borrowed during the callback.
 */
allblue_hid_status_t allblue_hid_watch_input_reports(allblue_hid_device_t *dev,
                                                     allblue_hid_watch_report_fn cb,
                                                     void *user_data,
                                                     uint64_t *out_watch_id);

/**
 * External unwatch waits for the callback to finish. Self-unwatch permits its stack to return.
 */
allblue_hid_status_t allblue_hid_unwatch(allblue_hid_device_t *dev, uint64_t watch_id);

allblue_hid_status_t allblue_hid_watcher_open(allblue_hid_device_t *dev,
                                              size_t queue_capacity,
                                              allblue_hid_doorbell_fn on_readable,
                                              void *user_data,
                                              allblue_hid_watcher_t **out);

/**
 * Returns TIMEOUT when empty. A zero-byte report succeeds and still returns its ID.
 */
allblue_hid_status_t allblue_hid_watcher_try_read(allblue_hid_watcher_t *p,
                                                  uint8_t *out_report_id,
                                                  uint8_t *buf,
                                                  size_t cap,
                                                  size_t *out_len);

void allblue_hid_watcher_close(allblue_hid_watcher_t *p);

#ifdef __cplusplus
}  // extern "C"
#endif  // __cplusplus

#endif  /* ALLBLUE_HID_H */
