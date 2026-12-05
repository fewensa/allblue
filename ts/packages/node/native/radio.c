#include "common.h"
enum { wifi_security_open = 0, wifi_security_wpa2 = 1, wifi_security_wpa3 = 2,
       wifi_security_unsupported = 3 };

static const char *wifi_security_name(int32_t value) {
    switch (value) {
    case wifi_security_open: return "open";
    case wifi_security_wpa2: return "wpa2Personal";
    case wifi_security_wpa3: return "wpa3Personal";
    default: return "unsupported";
    }
}


typedef struct AccessPoint {
    const char *ssid;
    int32_t security;
    allblue_wifi_radio_t radio;
    struct AccessPoint *next;
} AccessPoint;

typedef struct {
    allblue_wifi_session_t *raw;
    Api api;
} RadioSession;
static const napi_type_tag session_tag = { UINT64_C(0x355d87b4575a4ce2), UINT64_C(0xacd013e180493c80) };

typedef struct {
    allblue_wifi_cancellation_t *raw;
    Api api;
} RadioToken;

static const napi_type_tag token_tag = { UINT64_C(0xe4ee05865baade26), UINT64_C(0x24b787650eea8224) };

static void free_token(napi_env env, void *data, void *hint) {
    (void)env; (void)hint;
    RadioToken *t = data;
    t->api.allblue_wifi_cancellation_free(t->raw);
    free(t);
}

napi_value wifi_token(napi_env env, napi_callback_info info) {
    void *ctx;
    napi_value value;
    if (!get_args(env, info, 0, NULL, &ctx)) return NULL;
    Binding *b = ctx;
    if (!b->api.allblue_wifi_cancellation_new || !b->api.allblue_wifi_cancel || !b->api.allblue_wifi_cancellation_free) {
        napi_get_undefined(env, &value);
        return value;
    }
    RadioToken *t = calloc(1, sizeof(*t));
    if (!t) return fail(env, "Out of memory");
    t->api = b->api;
    t->raw = t->api.allblue_wifi_cancellation_new();
    if (!t->raw || napi_create_external(env, t, free_token, NULL, &value) != napi_ok) {
        free_token(env, t, NULL);
        return fail(env, "Cannot create cancellation token");
    }
    napi_type_tag_object(env, value, &token_tag);
    return value;
}

static RadioToken *get_token(napi_env env, napi_value value) {
    bool match = false;
    void *ptr = NULL;
    if (!value || napi_check_object_type_tag(env, value, &token_tag, &match) != napi_ok ||
        !match || napi_get_value_external(env, value, &ptr) != napi_ok) {
        fail(env, "Invalid Wi-Fi cancellation token");
        return NULL;
    }
    return ptr;
}

napi_value wifi_cancel(napi_env env, napi_callback_info info) {
    napi_value arg, undef;
    if (!get_args(env, info, 1, &arg, NULL)) return NULL;
    RadioToken *t = get_token(env, arg);
    if (!t) return NULL;
    t->api.allblue_wifi_cancel(t->raw);
    napi_get_undefined(env, &undef);
    return undef;
}

static void finalize(napi_env env, void *data, void *hint) {
    (void)env; (void)hint;
    RadioSession *session = data;
    if (session->raw) session->api.allblue_wifi_session_close(session->raw);
    free(session);
}
allblue_wifi_config_t *parse_wifi(napi_env env, Job *j, napi_value arg) {
    allblue_wifi_config_t *c = &j->radio.config;
    napi_value token = property(env, arg, "token");
    if (token) {
        RadioToken *t = get_token(env, token);
        if (!t || napi_create_reference(env, token, 1, &j->radio.token) != napi_ok) return NULL;
        c->cancellation = t->raw;
    }
    c->struct_size = sizeof(*c);
    c->ssid = net_string(env, &j->arena, property(env, arg, "ssid"));
    c->passphrase = net_string(env, &j->arena, property(env, arg, "passphrase"));
    c->timeout_ms = net_number(env, arg, "timeoutMs", UINT32_MAX);
    c->security = net_number(env, arg, "security", wifi_security_unsupported);
    c->match_prefix = net_number(env, arg, "matchPrefix", 1);
    c->persistent = net_number(env, arg, "persistent", 1);
    return c;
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
        if (!parse_wifi(env, j, arg)) return 0;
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

static void copy_radio(Arena *arena, allblue_wifi_radio_t *dst, const allblue_wifi_radio_t *src) {
    if (!src) return;
    *dst = *src;
    dst->bssid = arena_text(arena, src->bssid);
}
static void radio_fields(napi_env env, napi_value obj, const allblue_wifi_radio_t *r) {
    static const char *bands[] = {"unknown", "2.4ghz", "5ghz", "6ghz"};
    set_text(env, obj, "band", bands[r->band < 4 ? r->band : 0]);
    set_text(env, obj, "bssid", r->bssid);
    if (r->has_rssi) napi_set_named_property(env, obj, "rssiDbm", integer(env, r->rssi_dbm));
    if (r->frequency_mhz) napi_set_named_property(env, obj, "frequencyMhz", integer(env, r->frequency_mhz));
    if (r->has_timestamp) {
        napi_value ms;
        napi_create_double(env, (double)r->seen_timestamp_ms, &ms);
        napi_set_named_property(env, obj, "seenTimestampMs", ms);
    }
}
static void on_point(const allblue_wifi_access_point_t *point, void *ctx) {
    Job *j = ctx;
    AccessPoint *copy = arena_alloc(&j->arena, 1, sizeof(*copy));
    if (!copy) return;
    copy->ssid = arena_text(&j->arena, point->ssid);
    copy->security = point->security;
    if (j->api.allblue_wifi_access_point_radio)
        copy_radio(&j->arena, &copy->radio, j->api.allblue_wifi_access_point_radio(point));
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
    if (j->api.allblue_wifi_info_radio)
        copy_radio(&j->arena, &j->radio.radio, j->api.allblue_wifi_info_radio(info));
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
            radio_fields(env, obj, &p->radio);
            set_text(env, obj, "ssid", p->ssid);
            set_text(env, obj, "security", wifi_security_name(p->security));
            napi_set_element(env, value, --i, obj);
        }
    } else if (j->radio.info) {
        allblue_wifi_info_t *i = j->radio.info;
        napi_create_object(env, &value);
        radio_fields(env, value, &j->radio.radio);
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

typedef struct {
    allblue_wifi_state_watch_t *raw;
    Api api;
} RadioStateWatch;
static const napi_type_tag state_watch_tag = { UINT64_C(0xe82f026f219a4363), UINT64_C(0x9688c5a6d1305dfc) };

static void *tagged_external(napi_env env, napi_value value, const napi_type_tag *tag) {
    bool match = false;
    void *result = NULL;
    if (napi_check_object_type_tag(env, value, tag, &match) != napi_ok || !match ||
        napi_get_value_external(env, value, &result) != napi_ok) {
        fail(env, "Invalid hotspot handle");
        return NULL;
    }
    return result;
}

static void clear_state_watch(RadioStateWatch *watch) {
    if (!watch->raw) return;
    watch->api.allblue_wifi_state_free(watch->raw);
    watch->raw = NULL;
}

static void finalize_state_watch(napi_env env, void *data, void *hint) {
    (void)env; (void)hint;
    RadioStateWatch *watch = data;
    clear_state_watch(watch);
    free(watch);
}

napi_value wifi_watch_state(napi_env env, napi_callback_info info) {
    napi_value arg, token;
    if (!get_args(env, info, 1, &arg, NULL)) return NULL;
    RadioSession *session = tagged_external(env, arg, &session_tag);
    if (!session) return NULL;
    Api *api = &session->api;
    if (!api->allblue_wifi_session_watch_state || !api->allblue_wifi_state_next ||
        !api->allblue_wifi_state_free) {
        napi_throw(env, js_error(env, ALLBLUE_ERR_UNSUPPORTED, "Native hotspot state observation is unavailable"));
        return NULL;
    }
    RadioStateWatch *watch = calloc(1, sizeof(*watch));
    if (!watch) return fail(env, "Out of memory");
    watch->api = *api;
    int status = api->allblue_wifi_session_watch_state(session->raw, &watch->raw);
    if (status != ALLBLUE_OK) {
        free(watch);
        napi_throw(env, js_error(env, status, api->allblue_last_error_message()));
        return NULL;
    }
    if (napi_create_external(env, watch, finalize_state_watch, NULL, &token) != napi_ok) {
        finalize_state_watch(env, watch, NULL);
        return fail(env, "Cannot create hotspot watch");
    }
    napi_type_tag_object(env, token, &state_watch_tag);
    return token;
}

napi_value wifi_state_next(napi_env env, napi_callback_info info) {
    napi_value arg, result;
    if (!get_args(env, info, 1, &arg, NULL)) return NULL;
    RadioStateWatch *watch = tagged_external(env, arg, &state_watch_tag);
    if (!watch) return NULL;
    int32_t state = -1;
    int status = watch->raw ? watch->api.allblue_wifi_state_next(watch->raw, 0, &state) : ALLBLUE_OK;
    if (status == ALLBLUE_ERR_TIMEOUT) napi_get_undefined(env, &result);
    else if (status != ALLBLUE_OK) {
        napi_throw(env, js_error(env, status, watch->api.allblue_last_error_message()));
        return NULL;
    } else if (state < 0) napi_get_null(env, &result);
    else result = integer(env, state);
    return result;
}

napi_value wifi_state_stop(napi_env env, napi_callback_info info) {
    napi_value arg, result;
    if (!get_args(env, info, 1, &arg, NULL)) return NULL;
    RadioStateWatch *watch = tagged_external(env, arg, &state_watch_tag);
    if (!watch) return NULL;
    clear_state_watch(watch);
    napi_get_undefined(env, &result);
    return result;
}
