#include "sdk.h"
#include <stdio.h>
#include <string.h>

typedef struct {
    char **values;
    size_t count;
} OwnedText;

struct NetDiscovery {
    Strings strings;
    allblue_net_discovery_options_t options;
    allblue_network_binding_t network;
    allblue_net_candidate_t *tcp;
    allblue_udp_probe_t *udp;
    allblue_udp_schedule_t *schedules;
    OwnedText mdns;
    const allblue_open_control_t *control;
    bool interactive;
};

static napi_value array(Fields *fields, const char *name, size_t *count) {
    napi_value value = ab_property(fields->env, fields->object, name);
    uint32_t length = 0;
    if (value && (napi_get_array_length(fields->env, value, &length) != napi_ok || length > 1024)) fields->ok = false;
    *count = fields->ok ? length : 0;
    return value;
}

static napi_value element(Fields *fields, napi_value values, size_t index) {
    napi_value value = NULL;
    if (napi_get_element(fields->env, values, (uint32_t)index, &value) != napi_ok) fields->ok = false;
    return value;
}

static bool parse_tcp(Fields *f, NetDiscovery *discovery) {
    napi_value values = array(f, "tcpCandidates", &discovery->options.tcp_candidate_count);
    const size_t count = discovery->options.tcp_candidate_count;
    if (!count) return f->ok;
    discovery->tcp = calloc(count, sizeof(*discovery->tcp));
    if (!discovery->tcp) return false;
    discovery->options.tcp_candidates = discovery->tcp;
    for (size_t i = 0; i < count; i++) {
        Fields item = {true, f->env, element(f, values, i), f->strings};
        discovery->tcp[i].host = ab_get_text(&item, "host", true);
        discovery->tcp[i].port = (uint16_t)ab_get_number(&item, "port", 1, UINT16_MAX, 0);
        if (!item.ok || !discovery->tcp[i].port) return false;
    }
    return f->ok;
}

static bool parse_mdns(Fields *f, NetDiscovery *discovery) {
    napi_value values = array(f, "mdnsServiceTypes", &discovery->options.mdns_service_count);
    const size_t count = discovery->options.mdns_service_count;
    if (!count) return f->ok;
    discovery->mdns.values = calloc(count, sizeof(char *));
    if (!discovery->mdns.values) return false;
    discovery->options.mdns_service_types = (const char *const *)discovery->mdns.values;
    for (size_t i = 0; i < count; i++) {
        char *type = ab_copy_string(f->env, element(f, values, i), 255);
        if (!type) return false;
        discovery->mdns.values[discovery->mdns.count++] = type;
    }
    return f->ok;
}

static bool parse_udp(Fields *f, NetDiscovery *discovery) {
    napi_value values = array(f, "udpProbes", &discovery->options.udp_probe_count);
    const size_t count = discovery->options.udp_probe_count;
    if (!count) return f->ok;
    discovery->udp = calloc(count, sizeof(*discovery->udp));
    discovery->schedules = calloc(count, sizeof(*discovery->schedules));
    if (!discovery->udp || !discovery->schedules) return false;
    discovery->options.udp_probes = discovery->udp;
    discovery->options.udp_schedules = discovery->schedules;
    for (size_t i = 0; i < count; i++) {
        Fields item = {true, f->env, element(f, values, i), f->strings};
        allblue_udp_probe_t *probe = &discovery->udp[i];
        allblue_udp_schedule_t *schedule = &discovery->schedules[i];
        probe->host = ab_get_text(&item, "host", false);
        probe->target = (int32_t)ab_get_number(&item, "target", 0, 5, 0);
        probe->port = (uint16_t)ab_get_number(&item, "port", 1, UINT16_MAX, 0);
        probe->response_port = (uint16_t)ab_get_number(&item, "responsePort", 0, UINT16_MAX, 0);
        probe->interval_ms = (uint32_t)ab_get_number(&item, "intervalMs", 0, UINT32_MAX, 0);
        schedule->start_after_ms = (uint32_t)ab_get_number(&item, "startAfterMs", 0, UINT32_MAX, 0);
        schedule->max_hosts = (uint16_t)ab_get_number(&item, "maxHosts", 0, UINT16_MAX, 0);
        const uint8_t *bytes;
        size_t length;
        if (!item.ok || !probe->port || !ab_view(f->env, ab_property(f->env, item.object, "payload"), &bytes, &length) ||
            length > UINT16_MAX) return false;
        uint8_t *copy = malloc(length ? length : 1);
        if (!copy) return false;
        if (length) memcpy(copy, bytes, length);
        probe->payload = copy;
        probe->payload_len = length;
    }
    return f->ok;
}

NetDiscovery *ab_net_discovery_parse(napi_env env, napi_value args, const allblue_open_control_t *control) {
    NetDiscovery *discovery = calloc(1, sizeof(*discovery));
    if (!discovery) return NULL;
    discovery->control = control;
    Fields f = {true, env, args, &discovery->strings};
    discovery->interactive = ab_get_bool(&f, "interactive", false);
    discovery->options.struct_size = sizeof(discovery->options);
    discovery->options.repeat_responses = ab_get_bool(&f, "repeatResponses", false);
    discovery->options.stop_udp_on_first_match = ab_get_bool(&f, "stopUdpOnFirstMatch", false);
    discovery->options.defer_udp_match = ab_get_bool(&f, "deferUdpMatch", false);
    discovery->options.mdns_destination = ab_get_text(&f, "mdnsDestination", false);
    napi_value bind = ab_property(env, args, "bind");
    if (bind) {
        Fields binding = {true, env, bind, &discovery->strings};
        f.ok &= ab_network(&binding, &discovery->network);
        discovery->options.bind = &discovery->network;
    }
    if (!parse_mdns(&f, discovery) || !parse_tcp(&f, discovery) || !parse_udp(&f, discovery)) {
        ab_net_discovery_free(discovery);
        return NULL;
    }
    return discovery;
}

int ab_net_discovery_start(NetDiscovery *discovery, allblue_net_device_fn on_device,
    allblue_net_finished_fn on_finished, void *ctx, allblue_discoverer_t **out) {
    discovery->options.on_finished = on_finished;
    return allblue_discover_net_with_access(&discovery->options, discovery->interactive, discovery->control,
        on_device, ctx, out);
}

void ab_net_discovery_free(NetDiscovery *discovery) {
    if (!discovery) return;
    if (discovery->udp) {
        for (size_t i = 0; i < discovery->options.udp_probe_count; i++) free((void *)discovery->udp[i].payload);
    }
    for (size_t i = 0; i < discovery->mdns.count; i++) free(discovery->mdns.values[i]);
    free(discovery->mdns.values);
    free(discovery->tcp);
    free(discovery->udp);
    free(discovery->schedules);
    ab_free_strings(&discovery->strings);
    free(discovery);
}

struct NetRecord {
    allblue_net_detail_t detail;
    allblue_txt_record_t *txt;
    char *instance;
};

static bool clone_text(const char **out, const char *value) {
    *out = value ? strdup(value) : NULL;
    return !value || *out;
}

NetRecord *ab_net_record_copy(const allblue_net_detail_t *detail) {
    if (detail->txt_count > 1024 || detail->raw_probe_length > ALLBLUE_NAPI_MAX_COPY) return NULL;
    NetRecord *record = calloc(1, sizeof(*record));
    if (!record) return NULL;
    record->detail.port = detail->port;
    record->detail.protocol = detail->protocol;
    record->detail.bind.interface_index = detail->bind.interface_index;
    record->detail.bind.network_handle = detail->bind.network_handle;
    const char *instance = allblue_net_service_instance_name(detail);
    if (instance) record->instance = strdup(instance);
    if ((instance && !record->instance) ||
        !clone_text(&record->detail.host, detail->host) || !clone_text(&record->detail.hostname, detail->hostname) ||
        !clone_text(&record->detail.service_type, detail->service_type) ||
        !clone_text(&record->detail.bind.interface_name, detail->bind.interface_name) ||
        !clone_text(&record->detail.bind.local_ip, detail->bind.local_ip)) goto failed;
    if (detail->raw_probe_length) {
        uint8_t *raw = malloc(detail->raw_probe_length);
        if (!raw) goto failed;
        memcpy(raw, detail->raw_probe_response, detail->raw_probe_length);
        record->detail.raw_probe_response = raw;
        record->detail.raw_probe_length = detail->raw_probe_length;
    }
    if (detail->txt_count) {
        record->txt = calloc(detail->txt_count, sizeof(*record->txt));
        if (!record->txt) goto failed;
        record->detail.txt_records = record->txt;
        record->detail.txt_count = detail->txt_count;
        for (size_t i = 0; i < record->detail.txt_count; i++) {
            const allblue_txt_record_t *source = &detail->txt_records[i];
            if (source->length > ALLBLUE_NAPI_MAX_COPY || !clone_text(&record->txt[i].key, source->key)) goto failed;
            if (source->length) {
                uint8_t *value = malloc(source->length);
                if (!value) goto failed;
                memcpy(value, source->value, source->length);
                record->txt[i].value = value;
                record->txt[i].length = source->length;
            }
        }
    }
    return record;
failed:
    ab_net_record_free(record);
    return NULL;
}

void ab_net_record_free(NetRecord *record) {
    if (!record) return;
    free((void *)record->detail.host);
    free((void *)record->detail.hostname);
    free((void *)record->detail.service_type);
    free((void *)record->detail.bind.interface_name);
    free((void *)record->detail.bind.local_ip);
    free((void *)record->detail.raw_probe_response);
    for (size_t i = 0; i < record->detail.txt_count; i++) {
        free((void *)record->txt[i].key);
        free((void *)record->txt[i].value);
    }
    free(record->txt);
    free(record->instance);
    free(record);
}

static void field(napi_env env, napi_value obj, const char *name, napi_value value) {
    if (value) napi_set_named_property(env, obj, name, value);
}

static void text(napi_env env, napi_value obj, const char *name, const char *value) {
    if (value && *value) field(env, obj, name, ab_text(env, value, NAPI_AUTO_LENGTH));
}

napi_value ab_binding_value(napi_env env, const allblue_network_binding_t *binding) {
    napi_value obj = NULL;
    if (napi_create_object(env, &obj) != napi_ok) return NULL;
    text(env, obj, "interfaceName", binding->interface_name);
    text(env, obj, "localIp", binding->local_ip);
    if (binding->interface_index) field(env, obj, "interfaceIndex", ab_int(env, binding->interface_index));
    if (binding->network_handle) field(env, obj, "networkHandle", ab_int(env, (int64_t)binding->network_handle));
    return obj;
}

napi_value ab_net_record_value(napi_env env, const NetRecord *record) {
    const allblue_net_detail_t *d = &record->detail;
    napi_value obj = NULL;
    if (napi_create_object(env, &obj) != napi_ok) return NULL;
    text(env, obj, "host", d->host);
    text(env, obj, "hostname", d->hostname);
    text(env, obj, "serviceType", d->service_type);
    text(env, obj, "serviceInstanceName", record->instance);
    field(env, obj, "port", ab_int(env, d->port));
    field(env, obj, "protocol", ab_int(env, d->protocol));
    field(env, obj, "bind", ab_binding_value(env, &d->bind));
    if (d->raw_probe_response) field(env, obj, "rawProbeResponse", ab_bytes(env, d->raw_probe_response, d->raw_probe_length));
    napi_value txt = NULL;
    if (napi_create_array_with_length(env, d->txt_count, &txt) == napi_ok) {
        for (size_t i = 0; i < d->txt_count; i++) {
            napi_value item = NULL;
            if (napi_create_object(env, &item) != napi_ok) return NULL;
            text(env, item, "key", record->txt[i].key);
            field(env, item, "value", ab_bytes(env, record->txt[i].value, record->txt[i].length));
            napi_set_element(env, txt, (uint32_t)i, item);
        }
        field(env, obj, "txtRecords", txt);
    }
    return obj;
}

struct InterfaceRow {
    InterfaceRow *next;
    allblue_net_interface_t value;
    char interface_name[128];
    char local_ip[64];
};

typedef struct {
    InterfaceRow *head;
    InterfaceRow **next;
    bool failed;
} InterfaceRows;

static void interface_row(const allblue_net_interface_t *interface, void *data) {
    InterfaceRows *rows = data;
    if (rows->failed) return;
    InterfaceRow *row = calloc(1, sizeof(*row));
    if (!row) {
        rows->failed = true;
        return;
    }
    row->value = *interface;
    if (interface->bind.interface_name) {
        snprintf(row->interface_name, sizeof(row->interface_name), "%s", interface->bind.interface_name);
        row->value.bind.interface_name = row->interface_name;
    }
    if (interface->bind.local_ip) {
        snprintf(row->local_ip, sizeof(row->local_ip), "%s", interface->bind.local_ip);
        row->value.bind.local_ip = row->local_ip;
    }
    *rows->next = row;
    rows->next = &row->next;
}

int ab_net_interfaces(InterfaceRow **out) {
    InterfaceRows rows = {.next = &rows.head};
    const int status = allblue_net_interfaces(interface_row, &rows);
    *out = rows.head;
    return status ? status : rows.failed ? ALLBLUE_ERR_INTERNAL : ALLBLUE_OK;
}

void ab_net_interfaces_free(InterfaceRow *row) {
    while (row) {
        InterfaceRow *next = row->next;
        free(row);
        row = next;
    }
}

napi_value ab_net_interfaces_value(napi_env env, const InterfaceRow *row) {
    napi_value output = NULL;
    if (napi_create_array(env, &output) != napi_ok) return NULL;
    for (uint32_t i = 0; row; i++, row = row->next) {
        napi_value value = ab_binding_value(env, &row->value.bind);
        if (!value) return NULL;
        field(env, value, "prefixLength", ab_int(env, row->value.prefix_len));
        field(env, value, "kind", ab_int(env, row->value.kind));
        if (napi_set_element(env, output, i, value) != napi_ok) return NULL;
    }
    return output;
}
