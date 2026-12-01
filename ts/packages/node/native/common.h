#ifndef ALLBLUE_NODE_COMMON_H
#define ALLBLUE_NODE_COMMON_H
#include <allblue/allblue.h>
#include <node_api.h>
#include <uv.h>
#include <stdlib.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include "api.h"

typedef struct {
    Api api;
    uv_lib_t library;
    int loaded;
} Binding;

typedef struct Parser Parser;
typedef struct {
    Api api;
    allblue_channel_t *raw;
    Parser *flow;
    size_t users;
    bool closing, closed, changing_flow;
    bool finalized, shutting_down, freeing;
    napi_async_cleanup_hook_handle hook;
    uv_loop_t *loop;
    uv_work_t cleanup_work;
} Channel;

typedef enum { OPEN, LOOPBACK, DEVICES, WRITE, READ, EXACT, TRY_READ, CLEAR,
               SET_FLOW, CLOSE } Operation;
typedef struct {
    napi_async_work work;
    napi_deferred promise;
    napi_ref owner;
    Operation op;
    Api api;
    Channel *channel;
    int status;
    bool interrupt, interrupt_started;
    uv_thread_t closer;
    uv_sem_t ready;
    char diagnostic[512];
    uint8_t *bytes;
    size_t length, count;
    uint32_t timeout;
    int32_t mode;
    allblue_device_t *devices;
    allblue_custom_flow_t flow;
    Parser *parser;
    union {
        allblue_ble_open_opts_t ble;
        allblue_classic_open_opts_t classic;
        allblue_usb_open_opts_t usb;
        allblue_serial_open_opts_t serial;
    } endpoint;
    char *strings[6];
} Job;

napi_value fail(napi_env env, const char *text);
napi_value integer(napi_env env, int64_t value);
napi_value bytes(napi_env env, const uint8_t *data, size_t size);
napi_value js_error(napi_env env, int code, const char *message);
napi_value property(napi_env env, napi_value obj, const char *key);
char *string_copy(napi_env env, napi_value value);
int number(napi_env env, napi_value value, int64_t min, int64_t max, int64_t *result);
Channel *channel_arg(napi_env env, napi_value value);
void tag_channel(napi_env env, napi_value value);
void release_channel_user(Channel *c);
int get_args(napi_env env, napi_callback_info info, size_t want, napi_value *args, void **context);
int parse_endpoint(napi_env env, Job *job, napi_value obj);
int parse_flow(napi_env env, Job *job, napi_value obj);
void release_parser(Parser *parser);
bool attach_channel(napi_env env, Channel *c, napi_value *result);
bool track_channel(napi_env env, Channel *c);
void abandon_channel(Channel *c);
int open_channel(Job *job);
napi_value run_job(napi_env env, napi_callback_info info);
napi_value observe(napi_env env, napi_callback_info info);
napi_value stop_observing(napi_env env, napi_callback_info info);
napi_value lock_file(napi_env env, napi_callback_info info);
napi_value device_value(napi_env env, const allblue_device_t *device);
allblue_device_t *copy_device(const allblue_device_t *device);
void drop_device(allblue_device_t *device);
#endif
