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

typedef struct Allocation Allocation;
typedef struct { Allocation *head; bool failed; } Arena;
typedef struct {
    allblue_wifi_config_t config;
    napi_ref token;
    allblue_wifi_radio_t radio;
    allblue_wifi_info_t *info;
    struct AccessPoint *points;
    allblue_wifi_session_t *session;
} RadioJob;
typedef struct Pairing Pairing;
typedef struct Parser Parser;
typedef struct Submission Submission;
typedef struct {
    Api api;
    allblue_channel_t *raw;
    allblue_net_info_t net_info;
    bool has_net_info;
    int32_t disconnect_kind, disconnect_status;
    char disconnect_message[512];
    Parser *flow;
    size_t users;
    bool closing, closed, changing_flow;
    bool finalized, shutting_down, freeing;
    napi_async_cleanup_hook_handle hook;
    uv_loop_t *loop;
    uv_work_t cleanup_work;
} Channel;

typedef enum { OPEN, LOOPBACK, DEVICES, WRITE, READ, EXACT, TRY_READ, CLEAR,
               SET_FLOW, CLOSE, WIFI_SCAN, WIFI_CURRENT, WIFI_CONNECT, WIFI_CLOSE, BLE_ADAPTER, BLE_READ, BLE_MTU,
               BLE_PROFILE, BLE_WATCH_ADAPTER, BLE_WATCH_MTU, ACCESS, WRITE_REPORT } Operation;
typedef struct {
    napi_async_work work;
    napi_deferred promise;
    napi_ref open_token;
    const allblue_open_control_t *open_control;
    bool interactive;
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
    int32_t mode, response;
    bool ble_write;
    allblue_prepared_write_t *write_ticket;
    allblue_write_report_t write_report;
    Submission *submission;
    const char *characteristic;
    allblue_device_t *devices;
    int32_t access_operation;
    allblue_access_result_t *access_result;
    const allblue_pairing_dialog_t *pairing_dialog;
    napi_ref pairing_dialog_ref;
    Pairing *pairing_owner;
    allblue_custom_flow_t flow;
    Parser *parser;
    union {
        allblue_ble_open_opts_t ble;
        allblue_classic_open_opts_t classic;
        allblue_usb_open_opts_t usb;
        allblue_serial_open_opts_t serial;
        allblue_tcp_endpoint_t tcp;
        allblue_udp_endpoint_t udp;
    } endpoint;
    bool udp;
    Arena arena;
    RadioJob radio;
    allblue_ble_mtu_t mtu;
    allblue_ble_profile_info_t profile_info;
    allblue_ble_observer_t *ble_observer;
    const char *service;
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
napi_value discovery_current(napi_env env, napi_callback_info info);
napi_value discovery_observe(napi_env env, napi_callback_info info);
napi_value discovery_stop(napi_env env, napi_callback_info info);
napi_value open_token(napi_env env, napi_callback_info info);
napi_value cancel_open(napi_env env, napi_callback_info info);
int prepare_open_control(napi_env env, Job *job, napi_value endpoint);
int retain_open_control(napi_env env, napi_value token, napi_ref *ref, const allblue_open_control_t **control);
napi_value start_queued_discovery(napi_env env, napi_callback_info info);
napi_value next_queued_discovery(napi_env env, napi_callback_info info);
napi_value close_queued_discovery(napi_env env, napi_callback_info info);
int open_controlled_channel(Job *job);
allblue_endpoint_t job_endpoint(const Job *job);
int retain_pairing_dialog(napi_env env, Job *job, napi_value token);
void release_pairing_dialog(napi_env env, Job *job);
napi_value pairing_create(napi_env env, napi_callback_info info);
napi_value pairing_take(napi_env env, napi_callback_info info);
napi_value pairing_reply(napi_env env, napi_callback_info info);
napi_value pairing_cancel(napi_env env, napi_callback_info info);
napi_value pairing_close(napi_env env, napi_callback_info info);
int prepare_access(napi_env env, Job *job, napi_value request);
void execute_access(Job *job);
napi_value access_value(napi_env env, Job *job);
int parse_endpoint(napi_env env, Job *job, napi_value obj);
int parse_flow(napi_env env, Job *job, napi_value obj);
void release_parser(Parser *parser);
bool attach_channel(napi_env env, Channel *c, napi_value *result);
bool track_channel(napi_env env, Channel *c);
void abandon_channel(Channel *c);
int open_channel(Job *job);
napi_value run_job(napi_env env, napi_callback_info info);
int prepare_write(napi_env env, Job *job, napi_value input, napi_value mode);
void execute_write(Job *job);
void release_write(Job *job);
void settle_write_submission(napi_env env, Job *job);
napi_value write_report_value(napi_env env, Job *job);
napi_value cancel_writes(napi_env env, napi_callback_info info);
void record_disconnect_reason(Channel *channel);
napi_value disconnect_reason(napi_env env, napi_callback_info info);
napi_value net_interfaces(napi_env env, napi_callback_info info);
napi_value accept_udp(napi_env env, napi_callback_info info);
napi_value channel_net_info(napi_env env, napi_callback_info info);
napi_value accessory_start(napi_env env, napi_callback_info info);
napi_value accessory_next(napi_env env, napi_callback_info info);
napi_value accessory_close(napi_env env, napi_callback_info info);
napi_value wifi_token(napi_env env, napi_callback_info info);
napi_value wifi_cancel(napi_env env, napi_callback_info info);
napi_value wifi_watch_state(napi_env env, napi_callback_info info);
napi_value wifi_state_next(napi_env env, napi_callback_info info);
napi_value wifi_state_stop(napi_env env, napi_callback_info info);
napi_value observe(napi_env env, napi_callback_info info);
napi_value stop_observing(napi_env env, napi_callback_info info);
napi_value lock_file(napi_env env, napi_callback_info info);
napi_value device_value(napi_env env, const allblue_device_t *device);
typedef struct Advertisement Advertisement;
Advertisement *copy_advertisement(Arena *arena, Api *api, const allblue_device_t *device);
void set_advertisement(napi_env env, napi_value obj, const Advertisement *ad);
allblue_device_t *copy_device(const allblue_device_t *device);
void drop_device(allblue_device_t *device);
void *arena_alloc(Arena *a, size_t count, size_t size);
void arena_free(Arena *a);
void *arena_copy(Arena *a, const void *p, size_t n);
const char *arena_text(Arena *a, const char *s);
char *net_string(napi_env env, Arena *a, napi_value value);
uint32_t net_number(napi_env env, napi_value obj, const char *key, uint32_t max);
allblue_network_binding_t *net_bind(napi_env env, Arena *a, napi_value obj);
int parse_net(napi_env env, Job *j, napi_value obj);
int start_net(napi_env env, Api *api, napi_value obj, allblue_net_device_fn cb, allblue_net_finished_fn finished, void *ctx, allblue_discoverer_t **out);
allblue_net_detail_t *copy_net(Arena *a, const allblue_net_detail_t *src);
napi_value net_value(napi_env env, const allblue_net_detail_t *d);
napi_value binding_value(napi_env env, const allblue_network_binding_t *b);
void set_text(napi_env env, napi_value obj, const char *key, const char *value);
allblue_wifi_config_t *parse_wifi(napi_env env, Job *j, napi_value arg);
int parse_ble_candidates(napi_env env, Job *j, napi_value obj);
void execute_ble(Job *j);
napi_value ble_value(napi_env env, Job *j);
napi_value ble_listen(napi_env env, napi_callback_info info);
napi_value ble_stop(napi_env env, napi_callback_info info);
int prepare_radio(napi_env env, Job *j, napi_value arg);
void execute_radio(Job *j);
napi_value radio_value(napi_env env, Job *j);
#endif
