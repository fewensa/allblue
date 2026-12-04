#include "common.h"

static napi_value array(napi_env env, napi_value obj, const char *key, size_t *count) {
    napi_value v = property(env, obj, key);
    uint32_t n = 0;
    if (v && napi_get_array_length(env, v, &n) != napi_ok) fail(env, "Expected discovery array");
    *count = n;
    return v;
}
static napi_value element(napi_env env, napi_value list, uint32_t i) {
    napi_value v = NULL;
    if (napi_get_element(env, list, i, &v) != napi_ok) fail(env, "Invalid discovery item");
    return v;
}
int start_net(napi_env env, Api *api, napi_value obj, allblue_net_device_fn cb, allblue_net_finished_fn finished, void *ctx, allblue_discoverer_t **out) {
    Arena a = {0};
    allblue_net_discovery_options_t opts = {0};
    opts.struct_size = sizeof(opts);
    opts.repeat_responses = net_number(env, obj, "repeatResponses", 1);
    opts.on_finished = finished;
    opts.stop_udp_on_first_match = net_number(env, obj, "stopUdpOnFirstMatch", 1);
    opts.defer_udp_match = net_number(env, obj, "deferUdpMatch", 1);
    uint8_t interactive = net_number(env, obj, "interactive", 1);
    bool needs_schedule = opts.stop_udp_on_first_match != 0;
    opts.bind = net_bind(env, &a, property(env, obj, "bind"));
    opts.mdns_destination = net_string(env, &a, property(env, obj, "mdnsDestination"));
    napi_value services = array(env, obj, "mdnsServiceTypes", &opts.mdns_service_count);
    const char **types = arena_alloc(&a, opts.mdns_service_count, sizeof(*types));
    opts.mdns_service_types = types;
    for (size_t i = 0; types && i < opts.mdns_service_count; i++)
        types[i] = net_string(env, &a, element(env, services, (uint32_t)i));

    napi_value candidates = array(env, obj, "tcpCandidates", &opts.tcp_candidate_count);
    allblue_net_candidate_t *tcp = arena_alloc(&a, opts.tcp_candidate_count, sizeof(*tcp));
    opts.tcp_candidates = tcp;
    for (size_t i = 0; tcp && i < opts.tcp_candidate_count; i++) {
        napi_value v = element(env, candidates, (uint32_t)i);
        tcp[i].host = net_string(env, &a, property(env, v, "host"));
        tcp[i].port = net_number(env, v, "port", UINT16_MAX);
    }
    napi_value probes = array(env, obj, "udpProbes", &opts.udp_probe_count);
    allblue_udp_probe_t *udp = arena_alloc(&a, opts.udp_probe_count, sizeof(*udp));
    opts.udp_probes = udp;
    allblue_udp_schedule_t *schedules = arena_alloc(&a, opts.udp_probe_count, sizeof(*schedules));
    opts.udp_schedules = schedules;
    for (size_t i = 0; udp && schedules && i < opts.udp_probe_count; i++) {
        napi_value v = element(env, probes, (uint32_t)i);
        udp[i].host = net_string(env, &a, property(env, v, "host"));
        udp[i].port = net_number(env, v, "port", UINT16_MAX);
        udp[i].response_port = net_number(env, v, "responsePort", UINT16_MAX);
        udp[i].interval_ms = net_number(env, v, "intervalMs", UINT32_MAX);
        udp[i].target = net_number(env, v, "target", 5);
        schedules[i].start_after_ms = net_number(env, v, "startAfterMs", UINT32_MAX);
        schedules[i].max_hosts = net_number(env, v, "maxHosts", UINT16_MAX);
        needs_schedule |= udp[i].target >= 4 || schedules[i].start_after_ms != 0;
        napi_typedarray_type type;
        void *data;
        if (napi_get_typedarray_info(env, property(env, v, "payload"), &type, &udp[i].payload_len,
                                     &data, NULL, NULL) != napi_ok || type != napi_uint8_array) {
            fail(env, "Expected UDP probe byte payload");
            break;
        }
        udp[i].payload = arena_copy(&a, data, udp[i].payload_len);
    }
    bool pending;
    napi_is_exception_pending(env, &pending);
    int status = pending ? ALLBLUE_ERR_INVALID_ARG : a.failed ? ALLBLUE_ERR_INTERNAL
        : needs_schedule && !api->allblue_net_accept_udp ? ALLBLUE_ERR_UNSUPPORTED
        : api->allblue_discover_net_with_access
            ? api->allblue_discover_net_with_access(&opts, interactive, NULL, cb, ctx, out)
        : interactive ? ALLBLUE_ERR_UNSUPPORTED
        : api->allblue_discover_net(&opts, cb, ctx, out);
    arena_free(&a);
    return status;
}

typedef struct {
    napi_env env;
    napi_value array;
    uint32_t count;
} InterfaceRows;

static void interface_row(const allblue_net_interface_t *row, void *ctx) {
    InterfaceRows *rows = ctx;
    napi_value obj = binding_value(rows->env, &row->bind);
    const char *kinds[] = {"unknown", "wifi", "ethernet", "cellular", "loopback", "tunnel"};
    set_text(rows->env, obj, "kind", row->kind >= 0 && row->kind < 6 ? kinds[row->kind] : "unknown");
    napi_set_named_property(rows->env, obj, "prefixLen", integer(rows->env, row->prefix_len));
    napi_set_element(rows->env, rows->array, rows->count++, obj);
}

napi_value net_interfaces(napi_env env, napi_callback_info info) {
    void *ctx;
    if (!get_args(env, info, 0, NULL, &ctx)) return NULL;
    Binding *b = ctx;
    if (!b->loaded || !b->api.allblue_net_interfaces) {
        napi_throw(env, js_error(env, ALLBLUE_ERR_UNSUPPORTED, "Interface enumeration is unavailable"));
        return NULL;
    }
    InterfaceRows rows = {.env = env};
    if (napi_create_array(env, &rows.array) != napi_ok) return fail(env, "Cannot allocate interface array");
    int status = b->api.allblue_net_interfaces(interface_row, &rows);
    if (status) { napi_throw(env, js_error(env, status, b->api.allblue_last_error_message())); return NULL; }
    return rows.array;
}
