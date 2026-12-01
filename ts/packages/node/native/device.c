#include "common.h"

static char *duplicate(const char *s) {
    if (!s) return NULL;
    size_t n = strlen(s) + 1;
    char *copy = malloc(n);
    if (copy) memcpy(copy, s, n);
    return copy;
}
void drop_device(allblue_device_t *d) {
    if (!d) return;
    free((void *)d->name);
    free((void *)d->id);
    free((void *)d->path);
    free((void *)d->serial_number);
    free((void *)d->manufacturer_data);
    if (d->service_uuids) {
        for (size_t i = 0; i < d->service_uuids_len; ++i) free((void *)d->service_uuids[i]);
        free((void *)d->service_uuids);
    }
    free(d);
}
allblue_device_t *copy_device(const allblue_device_t *source) {
    allblue_device_t *d = malloc(sizeof(*d));
    if (!d) return NULL;
    *d = *source;
    d->id = duplicate(source->id);
    d->name = duplicate(source->name);
    d->path = duplicate(source->path);
    d->serial_number = duplicate(source->serial_number);
    d->manufacturer_data = NULL;
    d->service_uuids = NULL;
    if (!d->id || (source->name && !d->name) || (source->path && !d->path) ||
        (source->serial_number && !d->serial_number)) goto error;
    if (source->manufacturer_data_len) {
        uint8_t *copy = malloc(source->manufacturer_data_len);
        if (!copy) goto error;
        memcpy(copy, source->manufacturer_data, source->manufacturer_data_len);
        d->manufacturer_data = copy;
    }
    if (source->service_uuids_len) {
        const char **list = calloc(source->service_uuids_len, sizeof(*list));
        if (!list) goto error;
        d->service_uuids = list;
        for (size_t i = 0; i < d->service_uuids_len; ++i) {
            list[i] = duplicate(source->service_uuids[i]);
            if (!list[i]) goto error;
        }
    }
    return d;
error:
    drop_device(d);
    return NULL;
}
static napi_value string(napi_env env, const char *s) {
    napi_value value;
    if (s) napi_create_string_utf8(env, s, NAPI_AUTO_LENGTH, &value);
    else napi_get_null(env, &value);
    return value;
}
napi_value device_value(napi_env env, const allblue_device_t *d) {
    napi_value obj, list;
    napi_create_object(env, &obj);
#define SET(name, value) napi_set_named_property(env, obj, name, value)
    SET("id", string(env, d->id));
    SET("name", string(env, d->name));
    SET("transport", integer(env, d->transport));
    SET("rssi", integer(env, d->rssi));
    SET("connectable", integer(env, d->connectable));
    SET("paired", integer(env, d->paired));
    SET("vid", integer(env, d->vid));
    SET("pid", integer(env, d->pid));
    SET("interfaceNumber", integer(env, d->interface_number));
    SET("serialNumber", string(env, d->serial_number));
    SET("path", string(env, d->path));
    SET("companyId", integer(env, d->manufacturer_company_id));
    SET("data", bytes(env, d->manufacturer_data, d->manufacturer_data_len));
    napi_create_array_with_length(env, d->service_uuids_len, &list);
    for (size_t i = 0; i < d->service_uuids_len; ++i)
        napi_set_element(env, list, (uint32_t)i, string(env, d->service_uuids[i]));
    SET("services", list);
    return obj;
}
