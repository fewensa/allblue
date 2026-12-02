#include "common.h"

typedef struct AccessPoint {
    const char *ssid;
    int32_t security;
    struct AccessPoint *next;
} AccessPoint;

typedef struct {
    allblue_wifi_session_t *raw;
    Api api;
} RadioSession;
static const napi_type_tag session_tag = { UINT64_C(0x355d87b4575a4ce2), UINT64_C(0xacd013e180493c80) };

static void finalize(napi_env env, void *data, void *hint) {
    (void)env; (void)hint;
    RadioSession *session = data;
    if (session->raw) session->api.allblue_wifi_session_close(session->raw);
    free(session);
}
int prepare_radio(napi_env env, Job *j, napi_value arg) {
    if ((j->op == WIFI_SCAN && !j->api.allblue_wifi_scan) ||
        (j->op == WIFI_CURRENT && !j->api.allblue_wifi_current) ||
        (j->op == WIFI_CONNECT && (!j->api.allblue_wifi_connect || !j->api.allblue_wifi_session_close))) {
        napi_throw(env, js_error(env, ALLBLUE_ERR_UNSUPPORTED, "Native library lacks hotspot support"));
        return 0;
    }
    if (j->op == WIFI_SCAN) {
        int64_t n;
        if (!number(env, arg, 0, UINT32_MAX, &n)) return 0;
        j->timeout = (uint32_t)n;
    } else if (j->op == WIFI_CONNECT) {
        allblue_wifi_config_t *c = &j->radio.config;
        c->struct_size = sizeof(*c);
        c->ssid = net_string(env, &j->arena, property(env, arg, "ssid"));
        c->passphrase = net_string(env, &j->arena, property(env, arg, "passphrase"));
        c->timeout_ms = net_number(env, arg, "timeoutMs", UINT32_MAX);
        c->security = net_number(env, arg, "security", 2);
        c->match_prefix = net_number(env, arg, "matchPrefix", 1);
        c->persistent = net_number(env, arg, "persistent", 1);
    } else if (j->op == WIFI_CLOSE) {
        bool valid = false;
        void *ptr = NULL;
        if (napi_check_object_type_tag(env, arg, &session_tag, &valid) != napi_ok || !valid ||
            napi_get_value_external(env, arg, &ptr) != napi_ok) {
            fail(env, "Expected hotspot session");
            return 0;
        }
        RadioSession *session = ptr;
        j->radio.session = session->raw;
        session->raw = NULL;
    }
    if (j->arena.failed) fail(env, "Out of memory");
    bool pending;
    napi_is_exception_pending(env, &pending);
    return !pending;
}

static void on_point(const allblue_wifi_access_point_t *point, void *ctx) {
    Job *j = ctx;
    AccessPoint *copy = arena_alloc(&j->arena, 1, sizeof(*copy));
    if (!copy) return;
    copy->ssid = arena_text(&j->arena, point->ssid);
    copy->security = point->security;
    copy->next = j->radio.points;
    j->radio.points = copy;
    ++j->count;
}
static void on_info(const allblue_wifi_info_t *info, void *ctx) {
    Job *j = ctx;
    allblue_wifi_info_t *copy = arena_copy(&j->arena, info, sizeof(*copy));
    if (!copy) return;
    copy->ssid = arena_text(&j->arena, info->ssid);
    copy->gateway_ip = arena_text(&j->arena, info->gateway_ip);
    copy->bind.local_ip = arena_text(&j->arena, info->bind.local_ip);
    copy->bind.interface_name = arena_text(&j->arena, info->bind.interface_name);
    j->radio.info = copy;
}
void execute_radio(Job *j) {
    switch (j->op) {
    case WIFI_SCAN: j->status = j->api.allblue_wifi_scan(j->timeout, on_point, j); break;
    case WIFI_CURRENT: j->status = j->api.allblue_wifi_current(on_info, j); break;
    case WIFI_CONNECT:
        j->status = j->api.allblue_wifi_connect(&j->radio.config, on_info, j, &j->radio.session);
        break;
    case WIFI_CLOSE:
        j->status = j->api.allblue_wifi_session_close(j->radio.session);
        j->radio.session = NULL;
        break;
    default: break;
    }
    if (!j->status && j->arena.failed) j->status = ALLBLUE_ERR_INTERNAL;
}
napi_value radio_value(napi_env env, Job *j) {
    napi_value value;
    if (j->op == WIFI_CLOSE) {
        napi_get_undefined(env, &value);
    } else if (j->op == WIFI_SCAN) {
        napi_create_array_with_length(env, j->count, &value);
        uint32_t i = (uint32_t)j->count;
        for (AccessPoint *p = j->radio.points; p; p = p->next) {
            napi_value obj;
            napi_create_object(env, &obj);
            set_text(env, obj, "ssid", p->ssid);
            set_text(env, obj, "security", p->security == 2 ? "wpa3Personal" : p->security == 1 ? "wpa2Personal" : "open");
            napi_set_element(env, value, --i, obj);
        }
    } else if (j->radio.info) {
        allblue_wifi_info_t *i = j->radio.info;
        napi_create_object(env, &value);
        set_text(env, value, "ssid", i->ssid);
        set_text(env, value, "gatewayIp", i->gateway_ip);
        set_text(env, value, "localIp", i->bind.local_ip);
        napi_set_named_property(env, value, "prefixLen", integer(env, i->prefix_len));
        napi_set_named_property(env, value, "binding", binding_value(env, &i->bind));
        if (j->op == WIFI_CONNECT) {
            napi_value handle, result;
            RadioSession *s = calloc(1, sizeof(*s));
            if (!s) return NULL;
            if (napi_create_external(env, s, finalize, NULL, &handle) != napi_ok) { free(s); return NULL; }
            s->raw = j->radio.session;
            s->api = j->api;
            j->radio.session = NULL;
            napi_type_tag_object(env, handle, &session_tag);
            napi_create_object(env, &result);
            napi_set_named_property(env, result, "info", value);
            napi_set_named_property(env, result, "handle", handle);
            return result;
        }
    } else napi_get_null(env, &value);
    return value;
}
