#include "common.h"

allblue_net_detail_t *copy_net(Arena *a, const allblue_net_detail_t *s) {
    allblue_net_detail_t *d = arena_copy(a, s, sizeof(*d));
    if (!d) return NULL;
    d->host = arena_text(a, s->host);
    d->hostname = arena_text(a, s->hostname);
    d->service_type = arena_text(a, s->service_type);
    d->bind.interface_name = arena_text(a, s->bind.interface_name);
    d->bind.local_ip = arena_text(a, s->bind.local_ip);
    d->raw_probe_response = arena_copy(a, s->raw_probe_response, s->raw_probe_length);
    allblue_txt_record_t *txt = arena_alloc(a, s->txt_count, sizeof(*txt));
    d->txt_records = txt;
    for (size_t i = 0; txt && i < s->txt_count; i++) {
        txt[i].key = arena_text(a, s->txt_records[i].key);
        txt[i].length = s->txt_records[i].length;
        txt[i].value = arena_copy(a, s->txt_records[i].value, txt[i].length);
    }
    return a->failed ? NULL : d;
}
void set_text(napi_env env, napi_value obj, const char *key, const char *value) {
    if (value) {
        napi_value s;
        napi_create_string_utf8(env, value, NAPI_AUTO_LENGTH, &s);
        napi_set_named_property(env, obj, key, s);
    }
}
napi_value binding_value(napi_env env, const allblue_network_binding_t *b) {
    napi_value obj;
    napi_create_object(env, &obj);
    set_text(env, obj, "interfaceName", b->interface_name);
    set_text(env, obj, "localIp", b->local_ip);
    if (b->interface_index)
        napi_set_named_property(env, obj, "interfaceIndex", integer(env, b->interface_index));
    if (b->network_handle) {
        napi_value handle;
        napi_create_bigint_uint64(env, b->network_handle, &handle);
        napi_set_named_property(env, obj, "networkHandle", handle);
    }
    return obj;
}
napi_value net_value(napi_env env, const allblue_net_detail_t *d) {
    napi_value obj, txt;
    napi_create_object(env, &obj);
    set_text(env, obj, "kind", "net");
    set_text(env, obj, "host", d->host);
    set_text(env, obj, "hostname", d->hostname);
    set_text(env, obj, "serviceType", d->service_type);
    set_text(env, obj, "protocol", d->protocol == 0 ? "tcp" : "udp");
    napi_set_named_property(env, obj, "port", integer(env, d->port));
    if (d->bind.interface_name || d->bind.interface_index || d->bind.network_handle || d->bind.local_ip)
        napi_set_named_property(env, obj, "bind", binding_value(env, &d->bind));
    napi_set_named_property(env, obj, "rawProbeResponse", bytes(env, d->raw_probe_response, d->raw_probe_length));
    napi_create_array_with_length(env, d->txt_count, &txt);
    for (size_t i = 0; i < d->txt_count; i++) {
        napi_value record;
        napi_create_object(env, &record);
        set_text(env, record, "key", d->txt_records[i].key);
        napi_set_named_property(env, record, "value", bytes(env, d->txt_records[i].value, d->txt_records[i].length));
        napi_set_element(env, txt, (uint32_t)i, record);
    }
    napi_set_named_property(env, obj, "txtRecords", txt);
    return obj;
}

napi_value channel_net_info(napi_env env, napi_callback_info callback) {
    napi_value arg, obj;
    if (!get_args(env, callback, 1, &arg, NULL)) return NULL;
    Channel *channel = channel_arg(env, arg);
    if (!channel) return NULL;
    if (!channel->has_net_info) {
        napi_throw(env, js_error(env, ALLBLUE_ERR_UNSUPPORTED, "TCP metadata unavailable on this channel"));
        return NULL;
    }
    const allblue_net_info_t *info = &channel->net_info;
    napi_create_object(env, &obj);
    if (info->local_ip[0]) {
        set_text(env, obj, "localIp", info->local_ip);
        napi_set_named_property(env, obj, "localPort", integer(env, info->local_port));
    }
    if (info->remote_ip[0]) {
        set_text(env, obj, "remoteIp", info->remote_ip);
        napi_set_named_property(env, obj, "remotePort", integer(env, info->remote_port));
    }
    if (info->local_scope_id)
        napi_set_named_property(env, obj, "localScopeId", integer(env, info->local_scope_id));
    if (info->remote_scope_id)
        napi_set_named_property(env, obj, "remoteScopeId", integer(env, info->remote_scope_id));
    return obj;
}
