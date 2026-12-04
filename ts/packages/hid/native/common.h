#ifndef ALLBLUE_HID_NODE_COMMON_H
#define ALLBLUE_HID_NODE_COMMON_H

#include <allblue/allblue_hid.h>
#include <node_api.h>
#include <uv.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "api.h"

typedef struct {
    HidSymbols api;
    uv_lib_t library;
    int loaded;
} HidBinding;

typedef struct {
    HidSymbols api;
    allblue_hid_device_t *raw;
    size_t users;
    bool closing;
    bool closed;
    bool finalized;
    bool shutting_down;
    bool freeing;
    napi_async_cleanup_hook_handle hook;
    uv_loop_t *loop;
    uv_work_t cleanup_work;
} HidDevice;

typedef enum {
    HID_OP_OPEN = 0,
    HID_OP_LOOPBACK = 1,
    HID_OP_DEVICES = 2,
    HID_OP_WRITE_OUTPUT = 3,
    HID_OP_READ_INPUT = 4,
    HID_OP_CLEAR = 5,
    HID_OP_SEND_FEATURE = 6,
    HID_OP_GET_FEATURE = 7,
    HID_OP_CLOSE = 8,
    HID_OP_WRITE_REPORT = 9
} HidOperation;

typedef struct HidSubmission HidSubmission;

typedef struct {
    napi_async_work work;
    napi_deferred promise;
    napi_ref owner;
    napi_ref open_token;
    const allblue_hid_open_control_t *open_control;
    HidOperation op;
    HidSymbols api;
    HidDevice *device;
    int32_t status;
    bool interrupt;
    bool interrupt_started;
    uv_thread_t closer;
    uv_sem_t ready;
    char diagnostic[512];
    char *path;
    uint8_t report_id;
    uint8_t out_report_id;
    allblue_hid_prepared_write_t *write_ticket;
    allblue_hid_write_report_t write_report;
    HidSubmission *submission;
    uint8_t *bytes;
    size_t length;
    size_t count;
    int64_t timeout_ms;
    struct allblue_hid_info_t *devices;
} HidJob;

napi_value hid_fail(napi_env env, const char *text);
napi_value hid_int(napi_env env, int64_t value);
napi_value hid_bytes(napi_env env, const uint8_t *data, size_t size);
napi_value hid_js_error(napi_env env, int32_t code, const char *message);
napi_value hid_info_to_js(napi_env env, const struct allblue_hid_info_t *info);
struct allblue_hid_info_t *hid_copy_info(const struct allblue_hid_info_t *src);
void hid_drop_info(struct allblue_hid_info_t *info);
char *hid_string_copy(napi_env env, napi_value value);
int hid_number(napi_env env, napi_value value, int64_t min, int64_t max, int64_t *out);
int hid_get_args(napi_env env, napi_callback_info info, size_t want, napi_value *args, void **ctx);

HidDevice *hid_device_arg(napi_env env, napi_value value);
bool hid_track_device(napi_env env, HidDevice *dev);
bool hid_attach_device(napi_env env, HidDevice *dev, napi_value *result);
void hid_release_device_user(HidDevice *dev);
void hid_abandon_device(HidDevice *dev);

int32_t hid_open_loopback(const HidSymbols *api, allblue_hid_device_t **out_dev);
int hid_prepare_output(napi_env env, HidJob *job, napi_value callback);
void hid_execute_output(HidJob *job);
void hid_settle_output_submission(napi_env env, HidJob *job);
void hid_release_output(HidJob *job);
napi_value hid_output_report_value(napi_env env, HidJob *job);
napi_value hid_cancel_writes(napi_env env, napi_callback_info info);
napi_value hid_run_job(napi_env env, napi_callback_info info);
napi_value hid_observe(napi_env env, napi_callback_info info);
napi_value hid_discovery_status(napi_env env, napi_callback_info info);
napi_value hid_stop_observing(napi_env env, napi_callback_info info);
napi_value hid_open_token(napi_env env, napi_callback_info info);
napi_value hid_cancel_open(napi_env env, napi_callback_info info);
int hid_prepare_open_control(napi_env env, HidJob *job, napi_value token);
napi_value hid_discovery_current(napi_env env, napi_callback_info info);
napi_value hid_discovery_start(napi_env env, napi_callback_info info);
napi_value hid_discovery_next(napi_env env, napi_callback_info info);
napi_value hid_discovery_close(napi_env env, napi_callback_info info);
napi_value hid_lock_file(napi_env env, napi_callback_info info);

#endif
