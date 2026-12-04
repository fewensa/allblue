/* The SDK resolves its public ABI here. The fixture serial and HID targets
 * substitute handles opened by contract_peer. */
#define _GNU_SOURCE
#include "contract_peer.h"
#include <dlfcn.h>
#include <node_api.h>
#include <string.h>

void *fixture_open(Peer **peer, int cap, int mode, int mtu, int fallback);
void *fixture_hid(Peer **peer, int features);
int fixture_control(Peer *, const char *, int, int, const uint8_t *, size_t);
static Peer *peer;
static int capacity, mode, mtu, fallback, features;

allblue_status_t allblue_open_serial(const struct allblue_serial_open_opts_t *opts, allblue_channel_t **out) {
    if (!opts || strcmp(opts->path, "contract") || peer) return ALLBLUE_ERR_INVALID_ARG;
    *out = fixture_open(&peer, capacity, mode, mtu, fallback);
    return *out ? ALLBLUE_OK : ALLBLUE_ERR_INTERNAL;
}

allblue_status_t allblue_open_with_options(const allblue_endpoint_t *endpoint,
        const allblue_open_options_t *options, allblue_channel_t **out) {
    if (endpoint && endpoint->kind == ALLBLUE_TRANSPORT_SERIAL && endpoint->options) {
        const allblue_serial_open_opts_t *serial = endpoint->options;
        if (serial->path && strcmp(serial->path, "contract") == 0) {
            if (endpoint->struct_size != sizeof(*endpoint) || !options ||
                options->struct_size != sizeof(*options) || options->interactive)
                return ALLBLUE_ERR_INVALID_ARG;
            if (options->control) {
                uint32_t remaining;
                allblue_status_t status = allblue_open_control_remaining(options->control, &remaining);
                if (status != ALLBLUE_OK) return status;
            }
            return allblue_open_serial(serial, out);
        }
    }
    allblue_status_t (*open)(const allblue_endpoint_t *, const allblue_open_options_t *, allblue_channel_t **) =
        dlsym(RTLD_NEXT, "allblue_open_with_options");
    return open ? open(endpoint, options, out) : ALLBLUE_ERR_INTERNAL;
}

allblue_hid_status_t allblue_hid_open(const char *id, allblue_hid_device_t **out) {
    if (!id || strcmp(id, "contract") || peer) return ALLBLUE_HID_ERR_INVALID_ARG;
    *out = fixture_hid(&peer, features);
    return *out ? ALLBLUE_HID_OK : ALLBLUE_HID_ERR_INTERNAL;
}

static napi_value invoke(napi_env env, napi_callback_info info) {
    napi_value args[4], result;
    size_t count = 4, len = 0;
    int a, b;
    char op[64];
    void *data;
    if (napi_get_cb_info(env, info, &count, args, NULL, NULL) != napi_ok || count != 4 ||
        napi_get_value_string_utf8(env, args[0], op, sizeof(op), &len) != napi_ok || len >= sizeof(op)-1 ||
        napi_get_value_int32(env, args[1], &a) != napi_ok || napi_get_value_int32(env, args[2], &b) != napi_ok ||
        napi_get_buffer_info(env, args[3], &data, &len) != napi_ok) {
        napi_throw_type_error(env, NULL, "Invalid contract peer arguments"); return NULL;
    }
    int status = 0;
    if (!strcmp(op, "configure")) { capacity = a; mode = b; }
    else if (!strcmp(op, "transport")) { mtu = a; fallback = b; }
    else if (!strcmp(op, "features")) features = a;
    else if (!strcmp(op, "join")) contract_join(peer);
    else if (!strcmp(op, "free")) { contract_free(peer); peer = NULL; }
    else status = fixture_control(peer, op, a, b, data, len);
    napi_create_int32(env, status, &result);
    return result;
}
NAPI_MODULE_INIT() {
    (void)exports;
    napi_value fn;
    napi_create_function(env, "invoke", NAPI_AUTO_LENGTH, invoke, NULL, &fn);
    return fn;
}
