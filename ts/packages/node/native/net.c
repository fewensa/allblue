#include "common.h"

struct Allocation {
    Allocation *next;
    union {
        long double floating;
        long long integer;
        void *pointer;
    } alignment;
};
void *arena_alloc(Arena *a, size_t count, size_t size) {
    if (!count) return NULL;
    Allocation *p = count <= (SIZE_MAX - sizeof(*p)) / size
        ? calloc(1, sizeof(*p) + count * size) : NULL;
    if (!p) { a->failed = true; return NULL; }
    p->next = a->head;
    a->head = p;
    return p + 1;
}
void arena_free(Arena *a) {
    while (a->head) {
        Allocation *next = a->head->next;
        free(a->head);
        a->head = next;
    }
}
void *arena_copy(Arena *a, const void *src, size_t size) {
    void *p = arena_alloc(a, size, 1);
    if (p) memcpy(p, src, size);
    return p;
}
const char *arena_text(Arena *a, const char *s) {
    return s ? arena_copy(a, s, strlen(s) + 1) : NULL;
}
char *net_string(napi_env env, Arena *a, napi_value v) {
    if (!v) return NULL;
    size_t n;
    if (napi_get_value_string_utf8(env, v, NULL, 0, &n) != napi_ok) {
        fail(env, "Expected string");
        return NULL;
    }
    char *s = arena_alloc(a, n + 1, 1);
    if (s && (napi_get_value_string_utf8(env, v, s, n+1, &n) != napi_ok || strlen(s) != n)) {
        fail(env, "Invalid native string");
        return NULL;
    }
    return s;
}
uint32_t net_number(napi_env env, napi_value obj, const char *key, uint32_t max) {
    napi_value v = property(env, obj, key);
    int64_t n = 0;
    if (v) number(env, v, 0, max, &n);
    return (uint32_t)n;
}
allblue_network_binding_t *net_bind(napi_env env, Arena *a, napi_value obj) {
    if (!obj) return NULL;
    allblue_network_binding_t *b = arena_alloc(a, 1, sizeof(*b));
    if (!b) return NULL;
    b->interface_name = net_string(env, a, property(env, obj, "interfaceName"));
    b->local_ip = net_string(env, a, property(env, obj, "localIp"));
    b->interface_index = net_number(env, obj, "interfaceIndex", UINT32_MAX);
    napi_value handle = property(env, obj, "networkHandle");
    bool lossless = false;
    if (handle && (napi_get_value_bigint_uint64(env, handle, &b->network_handle, &lossless) != napi_ok || !lossless))
        fail(env, "Expected an unsigned 64-bit network handle");
    return b;
}
int parse_net(napi_env env, Job *j, napi_value obj) {
    allblue_network_binding_t *bind = net_bind(env, &j->arena, property(env, obj, "bind"));
    napi_value config = property(env, obj, "wifi");
    allblue_wifi_config_t *wifi = config ? parse_wifi(env, j, config) : NULL;
    if (config && !wifi) return 0;
    j->udp = net_number(env, obj, "udp", 1);
    if (j->udp ? !j->api.allblue_open_udp : !j->api.allblue_open_tcp) {
        napi_throw(env, js_error(env, ALLBLUE_ERR_UNSUPPORTED, "Native library lacks network channels"));
        return 0;
    }
    if (j->udp) {
        allblue_udp_endpoint_t *e = &j->endpoint.udp;
        e->struct_size = sizeof(*e);
        e->remote_host = net_string(env, &j->arena, property(env, obj, "remoteHost"));
        e->remote_port = net_number(env, obj, "remotePort", UINT16_MAX);
        e->local_port = net_number(env, obj, "localPort", UINT16_MAX);
        e->max_datagram_size = net_number(env, obj, "maxDatagramSize", UINT16_MAX);
        e->broadcast = net_number(env, obj, "broadcast", 1);
        e->multicast_group = net_string(env, &j->arena, property(env, obj, "multicastGroup"));
        e->bind = bind;
        e->wifi = wifi;
    } else {
        allblue_tcp_endpoint_t *e = &j->endpoint.tcp;
        e->struct_size = sizeof(*e);
        e->host = net_string(env, &j->arena, property(env, obj, "host"));
        e->port = net_number(env, obj, "port", UINT16_MAX);
        e->connect_timeout_ms = net_number(env, obj, "connectTimeoutMs", UINT32_MAX);
        e->enable_nagle = net_number(env, obj, "enableNagle", 1);
        e->overflow_policy = net_number(env, obj, "overflowPolicy", 3);
        e->read_buffer_capacity = net_number(env, obj, "readBufferCapacity", UINT32_MAX);
        e->disable_keepalive = net_number(env, obj, "disableKeepalive", 1);
        e->keepalive_idle_secs = net_number(env, obj, "idleSecs", UINT32_MAX);
        e->keepalive_interval_secs = net_number(env, obj, "intervalSecs", UINT32_MAX);
        e->keepalive_retries = net_number(env, obj, "retries", UINT32_MAX);
        e->recv_buffer_size = net_number(env, obj, "recvBufferSize", UINT32_MAX);
        e->send_buffer_size = net_number(env, obj, "sendBufferSize", UINT32_MAX);
        e->bind = bind;
        e->wifi = wifi;
    }
    if (j->arena.failed) fail(env, "Out of memory");
    bool pending;
    napi_is_exception_pending(env, &pending);
    return !pending;
}
