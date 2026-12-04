#include "common.h"

struct Advertisement {
    allblue_ble_advertisement_t fields;
    allblue_ble_manufacturer_record_t *manufacturer;
    allblue_ble_service_data_t *services;
};

Advertisement *copy_advertisement(Arena *arena, Api *api, const allblue_device_t *device) {
    allblue_ble_advertisement_t fields;
    if (device->transport != ALLBLUE_TRANSPORT_BLE || !api->allblue_device_ble_advertisement ||
        !api->allblue_device_ble_manufacturer_record || !api->allblue_device_ble_service_data ||
        api->allblue_device_ble_advertisement(device, &fields) != ALLBLUE_OK) return NULL;
    Advertisement *ad = arena_alloc(arena, 1, sizeof(*ad));
    if (!ad) return NULL;
    ad->fields = fields;
    ad->fields.address = arena_text(arena, fields.address);
    ad->fields.metadata.local_name = arena_text(arena, fields.metadata.local_name);
    ad->manufacturer = arena_alloc(arena, fields.manufacturer_record_count, sizeof(*ad->manufacturer));
    ad->services = arena_alloc(arena, fields.metadata.service_data_count, sizeof(*ad->services));
    if (arena->failed) return NULL;
    for (size_t i = 0; i < fields.manufacturer_record_count; ++i) {
        allblue_ble_manufacturer_record_t *record = &ad->manufacturer[i];
        if (api->allblue_device_ble_manufacturer_record(device, i, record) != ALLBLUE_OK) return NULL;
        record->data = arena_copy(arena, record->data, record->data_len);
    }
    for (size_t i = 0; i < fields.metadata.service_data_count; ++i) {
        allblue_ble_service_data_t *entry = &ad->services[i];
        if (api->allblue_device_ble_service_data(device, i, entry) != ALLBLUE_OK) return NULL;
        entry->uuid = arena_copy(arena, entry->uuid, entry->uuid_len);
        entry->data = arena_copy(arena, entry->data, entry->data_len);
    }
    return arena->failed ? NULL : ad;
}

void set_advertisement(napi_env env, napi_value obj, const Advertisement *ad) {
    if (!ad) return;
    const allblue_ble_advertisement_t *fields = &ad->fields;
    set_text(env, obj, "localName", fields->metadata.local_name);
    set_text(env, obj, "address", fields->address);
    if (fields->metadata.has_tx_power_level)
        napi_set_named_property(env, obj, "txPowerDbm", integer(env, fields->metadata.tx_power_level));
    napi_value records, services;
    napi_create_array_with_length(env, fields->manufacturer_record_count, &records);
    for (size_t i = 0; i < fields->manufacturer_record_count; ++i) {
        const allblue_ble_manufacturer_record_t *record = &ad->manufacturer[i];
        napi_value item;
        napi_create_object(env, &item);
        napi_set_named_property(env, item, "companyId", integer(env, record->company_id));
        napi_set_named_property(env, item, "data", bytes(env, record->data, record->data_len));
        napi_set_element(env, records, (uint32_t)i, item);
    }
    napi_create_object(env, &services);
    for (size_t i = 0; i < fields->metadata.service_data_count; ++i) {
        const allblue_ble_service_data_t *entry = &ad->services[i];
        napi_value key;
        napi_create_string_utf8(env, entry->uuid, entry->uuid_len, &key);
        napi_set_property(env, services, key, bytes(env, entry->data, entry->data_len));
    }
    napi_set_named_property(env, obj, "manufacturerData", records);
    napi_set_named_property(env, obj, "serviceData", services);
}
