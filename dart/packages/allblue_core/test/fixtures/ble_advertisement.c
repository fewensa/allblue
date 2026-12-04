#include <allblue/allblue.h>
#include <string.h>

/* A radio-free discovery provider for the Dart ABI test. The test compares
 * the public result with tests/sdk-contract/fixtures/ble-advertisement.json. */
static allblue_device_t devices[2];
static uint8_t frames[][4] = {{2, 21, 0, 255}, {0, 128}, {16, 0}};
static uint8_t battery[] = {0, 100};

allblue_status_t allblue_devices(int32_t transport, allblue_device_filter_fn filter,
                                 void *ctx, allblue_device_t **out, size_t *count) {
    (void)transport; (void)filter; (void)ctx;
    devices[0] = (allblue_device_t){.id="opaque-peripheral-id", .name="Stored sensor",
        .transport=ALLBLUE_TRANSPORT_BLE, .rssi=-70, .connectable=1,
        .manufacturer_data=frames[0], .manufacturer_data_len=4, .manufacturer_company_id=76};
    devices[1] = (allblue_device_t){.id="anonymous", .transport=ALLBLUE_TRANSPORT_BLE};
    *out = devices;
    *count = 2;
    return 0;
}

allblue_status_t allblue_device_ble_advertisement(const allblue_device_t *device,
                                                  allblue_ble_advertisement_t *out) {
    *out = (allblue_ble_advertisement_t){0};
    if (device == devices) {
        out->metadata = (allblue_ble_metadata_t){.local_name="Tag 17",
            .has_tx_power_level=1, .tx_power_level=-9, .service_data_count=1};
        out->manufacturer_record_count = 3;
    }
    return 0;
}

allblue_status_t allblue_device_ble_manufacturer_record(const allblue_device_t *device,
                         size_t i, allblue_ble_manufacturer_record_t *out) {
    if (device != devices || i >= 3) return ALLBLUE_ERR_INVALID_ARG;
    *out = (allblue_ble_manufacturer_record_t){
        .company_id=i == 1 ? 4660 : 76, .data=frames[i], .data_len=i == 0 ? 4 : 2};
    return 0;
}

allblue_status_t allblue_device_ble_service_data(const allblue_device_t *device,
                                       size_t i, allblue_ble_service_data_t *out) {
    if (device != devices || i != 0) return ALLBLUE_ERR_INVALID_ARG;
    *out = (allblue_ble_service_data_t){.uuid="180f", .uuid_len=4, .data=battery, .data_len=2};
    return 0;
}

void allblue_devices_free(allblue_device_t *rows, size_t count) {
    (void)rows; (void)count;
    memset(frames, 0xee, sizeof frames);
    memset(battery, 0xee, sizeof battery);
}
