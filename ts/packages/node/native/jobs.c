#include "common.h"

static void capture_failure(Job *j) {
    if (j->status) {
        const char *why = j->api.allblue_last_error_message();
        snprintf(j->diagnostic, sizeof(j->diagnostic), "%s", why ? why : "Native operation failed");
    }
}
static void interrupt_io(void *data) {
    Job *j = data;
    j->status = j->api.allblue_channel_close(j->channel->raw);
    capture_failure(j);
}
static void execute(napi_env env, void *data) {
    (void)env;
    Job *j = data;
    allblue_channel_t *ch = j->channel ? j->channel->raw : NULL;
    switch (j->op) {
    case BLE_ADAPTER: case BLE_READ: case BLE_MTU: case BLE_PROFILE:
    case BLE_WATCH_ADAPTER: case BLE_WATCH_MTU: execute_ble(j); break;
    case WIFI_SCAN: case WIFI_CURRENT: case WIFI_CONNECT: case WIFI_CLOSE: execute_radio(j); break;
    case OPEN: case LOOPBACK:
        j->status = open_channel(j);
        if (!j->status && j->op == OPEN && j->mode == ALLBLUE_TRANSPORT_NET && !j->udp &&
            j->api.allblue_channel_net_info) {
            j->channel->has_net_info = j->api.allblue_channel_net_info(j->channel->raw,
                &j->channel->net_info) == ALLBLUE_OK;
        }
        break;
    case ACCESS: execute_access(j); break;
    case DEVICES:
        j->status = j->api.allblue_devices(j->mode, NULL, NULL, &j->devices, &j->count);
        break;
    case WRITE:
        j->status = j->ble_write ? j->api.allblue_ble_write_characteristic(ch, j->characteristic,
            j->response, j->mode, j->bytes, j->length) : j->api.allblue_channel_write(ch, j->bytes, j->length, j->mode);
        break;
    case READ:
        j->status = j->api.allblue_channel_read(ch, j->bytes, j->length, j->timeout, &j->count);
        break;
    case EXACT:
        j->status = j->api.allblue_channel_read_exact(ch, j->bytes, j->length, j->timeout);
        j->count = j->length;
        break;
    case TRY_READ:
        j->status = j->api.allblue_channel_try_read(ch, j->bytes, j->length, &j->count);
        break;
    case CLEAR: j->status = j->api.allblue_channel_clear_read_buffer(ch); break;
    case SET_FLOW:
        j->status = j->api.allblue_channel_set_custom_flow(ch, j->parser ? &j->flow : NULL);
        break;
    case CLOSE:
        if (j->interrupt) {
            uv_sem_wait(&j->ready);
            if (j->interrupt_started) {
                uv_thread_join(&j->closer);
                return;
            }
        }
        j->status = j->api.allblue_channel_close(ch);
        break;
    default: break;
    }
    capture_failure(j);
}
static void discard(napi_env env, Job *j) {
    if (j->interrupt) uv_sem_destroy(&j->ready);
    if (j->access_result) j->api.allblue_access_result_free(j->access_result);
    release_parser(j->parser);
    if (j->owner) {
        release_channel_user(j->channel);
        napi_delete_reference(env, j->owner);
    } else if (j->channel) {
        abandon_channel(j->channel);
    }
    if (j->devices) j->api.allblue_devices_free(j->devices, j->count);
    for (size_t i = 0; i < sizeof(j->strings)/sizeof(*j->strings); ++i) free(j->strings[i]);
    arena_free(&j->arena);
    if (j->open_token) napi_delete_reference(env, j->open_token);
    release_pairing_dialog(env, j);
    if (j->radio.token) napi_delete_reference(env, j->radio.token);
    if (j->radio.session) j->api.allblue_wifi_session_close(j->radio.session);
    if (j->ble_observer) j->api.allblue_ble_observer_free(j->ble_observer);
    free(j->bytes);
    if (j->work) napi_delete_async_work(env, j->work);
    free(j);
}
static void complete(napi_env env, napi_status status, void *data) {
    Job *j = data;
    napi_value value;
    napi_get_undefined(env, &value);
    if (j->op == SET_FLOW) j->channel->changing_flow = false;
    if (j->op == CLOSE) j->channel->closed = true;
    if (status != napi_ok || j->status) {
        value = js_error(env, j->status ? j->status : ALLBLUE_ERR_INTERNAL, j->diagnostic);
        napi_reject_deferred(env, j->promise, value);
    } else {
        if (j->op == SET_FLOW || (j->op == OPEN && j->parser)) {
            release_parser(j->channel->flow);
            j->channel->flow = j->parser;
            j->parser = NULL;
        }
        if (j->op == OPEN || j->op == LOOPBACK) {
            if (attach_channel(env, j->channel, &value)) {
                j->channel = NULL;
            } else value = NULL;
        } else if (j->op == ACCESS) {
            value = access_value(env, j);
        } else if (j->op >= BLE_ADAPTER) {
            value = ble_value(env, j);
        } else if (j->op >= WIFI_SCAN) {
            value = radio_value(env, j);
        } else if (j->op == DEVICES) {
            napi_create_array_with_length(env, j->count, &value);
            for (size_t i = 0; i < j->count; ++i) {
                Arena arena = {0};
                napi_value item = device_value(env, &j->devices[i]);
                set_advertisement(env, item, copy_advertisement(&arena, &j->api, &j->devices[i]));
                napi_set_element(env, value, (uint32_t)i, item);
                arena_free(&arena);
            }
        } else if (j->op == READ || j->op == EXACT || j->op == TRY_READ) {
            value = bytes(env, j->bytes, j->count);
        }
        if (value) napi_resolve_deferred(env, j->promise, value);
        else napi_reject_deferred(env, j->promise, js_error(env, -10, "Cannot allocate result"));
    }
    discard(env, j);
}
static int prepare(napi_env env, Job *j, napi_value *args) {
    int64_t n;
    if (j->op == ACCESS) return prepare_access(env, j, args[2]);
    if (j->op == BLE_ADAPTER || j->op == BLE_WATCH_ADAPTER) return 1;
    if (j->op >= WIFI_SCAN && j->op <= WIFI_CLOSE) return prepare_radio(env, j, args[2]);
    if (j->op == DEVICES) {
        if (!number(env, args[2], 0, 5, &n)) return 0;
        j->mode = (int32_t)n;
        return 1;
    }
    if (j->op == OPEN || j->op == LOOPBACK) {
        j->channel = calloc(1, sizeof(Channel));
        if (!j->channel) { fail(env, "Out of memory"); return 0; }
        j->channel->api = j->api;
        if (!track_channel(env, j->channel)) return 0;
        return j->op == LOOPBACK || (parse_endpoint(env, j, args[2]) && prepare_open_control(env, j, args[2]));
    }
    Channel *c = channel_arg(env, args[1]);
    if (!c) return 0;
    if (c->closing) { napi_throw(env, js_error(env, -5, "Channel closed")); return 0; }
    if (napi_create_reference(env, args[1], 1, &j->owner) != napi_ok) return 0;
    j->channel = c;
    ++c->users;
    if (j->op == SET_FLOW) {
        if (c->changing_flow) { napi_throw(env, js_error(env, -8, "Flow change pending")); return 0; }
        napi_valuetype type;
        if (napi_typeof(env, args[2], &type) != napi_ok) return 0;
        return type == napi_null || parse_flow(env, j, args[2]);
    }
    if (j->op == BLE_READ) {
        j->characteristic = net_string(env, &j->arena, property(env, args[2], "characteristicUuid"));
        j->service = net_string(env, &j->arena, property(env, args[2], "serviceUuid"));
        bool pending;
        napi_is_exception_pending(env, &pending);
        if (pending) return 0;
        if (!j->characteristic || j->arena.failed) { fail(env, "Expected BLE characteristic UUID"); return 0; }
        if (!number(env, args[3], 0, UINT32_MAX, &n)) return 0;
        j->timeout = (uint32_t)n;
        j->length = 512;
        j->bytes = malloc(j->length);
        if (!j->bytes) { fail(env, "Out of memory"); return 0; }
    } else if (j->op == WRITE) {
        napi_typedarray_type type;
        void *ptr;
        napi_value payload = args[2];
        bool typed = false;
        napi_is_typedarray(env, payload, &typed);
        if (!typed) {
            if (!j->api.allblue_ble_write_characteristic) { fail(env, "BLE write overrides unavailable"); return 0; }
            j->ble_write = true;
            j->characteristic = net_string(env, &j->arena, property(env, payload, "characteristicUuid"));
            if (!number(env, property(env, payload, "response"), -1, 1, &n)) return 0;
            j->response = (int32_t)n;
            payload = property(env, payload, "data");
        }
        if (napi_get_typedarray_info(env, payload, &type, &j->length, &ptr, NULL, NULL) != napi_ok ||
            type != napi_uint8_array) { fail(env, "Expected Uint8Array"); return 0; }
        if (!number(env, args[3], 0, 1000, &n)) return 0;
        j->mode = (int32_t)n;
        // A JS backing store may be transferred or resized while work is queued.
        j->bytes = malloc(j->length ? j->length : 1);
        if (!j->bytes) { fail(env, "Out of memory"); return 0; }
        if (j->length) memcpy(j->bytes, ptr, j->length);
    } else if (j->op == READ || j->op == EXACT || j->op == TRY_READ) {
        if (!number(env, args[2], 0, UINT32_MAX, &n)) return 0;
        j->length = (size_t)n;
        if (!number(env, args[3], 0, UINT32_MAX, &n)) return 0;
        j->timeout = (uint32_t)n;
        j->bytes = malloc(j->length ? j->length : 1);
        if (!j->bytes) { fail(env, "Out of memory"); return 0; }
    }
    return 1;
}
napi_value run_job(napi_env env, napi_callback_info info) {
    napi_value args[4], label, promise;
    void *ctx;
    int64_t op;
    if (!get_args(env, info, 4, args, &ctx) || !number(env, args[0], OPEN, ACCESS, &op)) return NULL;
    Binding *b = ctx;
    if (!b->loaded) return fail(env, "Library not loaded");
    Job *j = calloc(1, sizeof(*j));
    if (!j) return fail(env, "Out of memory");
    j->api = b->api;
    j->op = (Operation)op;
    if (!prepare(env, j, args)) { discard(env, j); return NULL; }
    // All pool threads may be inside reads that only this close can wake.
    // Give the interrupt a separate lane while the async job owns its lifetime.
    if (j->op == CLOSE && j->channel->users > 1) {
        if (uv_sem_init(&j->ready, 0)) { discard(env, j); return fail(env, "Cannot schedule close"); }
        j->interrupt = true;
    }
    napi_create_string_utf8(env, "ALLBlue I/O", NAPI_AUTO_LENGTH, &label);
    if (napi_create_promise(env, &j->promise, &promise) != napi_ok ||
        napi_create_async_work(env, NULL, label, execute, complete, j, &j->work) != napi_ok ||
        napi_queue_async_work(env, j->work) != napi_ok) {
        discard(env, j);
        return fail(env, "Cannot schedule native I/O");
    }
    if (j->op == CLOSE) {
        j->channel->closing = true;
        if (j->interrupt) {
            j->interrupt_started = uv_thread_create(&j->closer, interrupt_io, j) == 0;
            uv_sem_post(&j->ready);
        }
    }
    if (j->op == SET_FLOW) j->channel->changing_flow = true;
    return promise;
}
