#ifndef ALLBLUE_TEST_CUSTOM_GATT_H
#define ALLBLUE_TEST_CUSTOM_GATT_H

/* Deterministic vendor-owned GATT connection, using only the public C API. */
struct vendor_gatt {
    struct loopback_driver driver;
    atomic_uint att_mtu;
    size_t read_count;
};

static allblue_status_t vendor_profile(void *ctx, allblue_ble_profile_info_t *out) {
    (void)ctx;
    strcpy(out->service_uuid, "ff00");
    strcpy(out->write_uuid, "ff02");
    strcpy(out->notify_uuid, "ff01");
    out->write_mode = ALLBLUE_WRITE_CHUNKED;
    return ALLBLUE_OK;
}

static allblue_status_t vendor_read(void *ctx, const char *service, const char *id,
        uint32_t timeout, uint8_t *value, size_t capacity, size_t *written) {
    struct vendor_gatt *driver = ctx;
    assert(!service || strcmp(service, "0000ff00-0000-1000-8000-00805f9b34fb") == 0);
    assert(strcmp(id, "0000ff01-0000-1000-8000-00805f9b34fb") == 0 && timeout == 250);
    assert(capacity >= 3);
    driver->read_count++;
    memcpy(value, "abc", 3);
    *written = 3;
    return ALLBLUE_OK;
}

static allblue_status_t vendor_mtu(void *ctx, uint32_t peer_limit, allblue_ble_mtu_t *out) {
    struct vendor_gatt *driver = ctx;
    out->att_mtu = atomic_load(&driver->att_mtu);
    out->max_write_payload = out->att_mtu - 3;
    out->peer_limit = peer_limit;
    out->effective_payload = out->max_write_payload;
    return ALLBLUE_OK;
}

static void custom_gatt(void) {
    struct vendor_gatt vendor = {0};
    atomic_init(&vendor.att_mtu, 23);
    allblue_custom_gatt_t hooks = { sizeof(hooks), 1, vendor_profile, vendor_read, vendor_mtu };
    allblue_custom_driver_v2_t table = external_table(&vendor.driver, ALLBLUE_DRIVER_STREAM);
    table.gatt = &hooks;
    allblue_channel_t *ch = NULL;
    allblue_ble_mtu_t mtu;
    /* A caller compiled against the original v2 table never supplies the pointer. */
    table.struct_size = offsetof(allblue_custom_driver_v2_t, gatt);
    assert(allblue_open_custom_v2(&table, ALLBLUE_DRIVER_BORROWED, 64, ALLBLUE_WRITE_DEFAULT, &ch) == ALLBLUE_OK);
    assert(allblue_ble_mtu(ch, &mtu) == ALLBLUE_ERR_UNSUPPORTED);
    allblue_channel_free(ch);
    table.struct_size = sizeof(table);
    hooks.read_value = NULL;
    assert(allblue_open_custom_v2(&table, ALLBLUE_DRIVER_BORROWED, 64, ALLBLUE_WRITE_DEFAULT, &ch) == ALLBLUE_ERR_INVALID_ARG);
    assert(!ch && vendor.driver.detached == 1 && vendor.driver.closed == 0);
    hooks.read_value = vendor_read;
    assert(allblue_open_custom_v2(&table, ALLBLUE_DRIVER_BORROWED, 64, ALLBLUE_WRITE_DEFAULT, &ch) == ALLBLUE_OK);
    hooks.read_value = NULL; /* The library copied the hooks at open. */
    allblue_ble_profile_info_t profile;
    assert(allblue_ble_profile_info(ch, &profile) == ALLBLUE_OK);
    assert(strcmp(profile.write_uuid, "0000ff02-0000-1000-8000-00805f9b34fb") == 0);
    uint8_t bytes[3] = {0};
    size_t length = 0;
    assert(allblue_ble_read_characteristic(ch, NULL, "ff01", bytes, 2, 250, &length) == ALLBLUE_ERR_PACKET_TOO_BIG);
    assert(length == 3 && bytes[0] == 0 && vendor.read_count == 1);
    assert(allblue_ble_read_characteristic(ch, "ff00", "ff01", bytes, 3, 250, &length) == ALLBLUE_OK);
    assert(length == 3 && memcmp(bytes, "abc", 3) == 0 && vendor.read_count == 2);
    allblue_ble_observer_t *observer = NULL;
    assert(allblue_ble_watch_mtu(ch, &observer) == ALLBLUE_OK);
    assert(allblue_ble_mtu_next(observer, 1000, &mtu) == ALLBLUE_OK && mtu.effective_payload == 20);
    atomic_store(&vendor.att_mtu, 100);
    assert(allblue_ble_mtu_next(observer, 2000, &mtu) == ALLBLUE_OK && mtu.effective_payload == 97);
    assert(allblue_channel_close(ch) == ALLBLUE_OK);
    assert(allblue_ble_mtu(ch, &mtu) == ALLBLUE_ERR_DISCONNECTED);
    assert(allblue_ble_read_characteristic(ch, NULL, "ff01", bytes, 3, 250, &length) == ALLBLUE_ERR_DISCONNECTED);
    assert(vendor.read_count == 2);
    allblue_channel_free(ch);
    allblue_ble_observer_cancel(observer);
    assert(allblue_ble_mtu_next(observer, 50, &mtu) == ALLBLUE_ERR_CANCELLED);
    allblue_ble_observer_free(observer);
    assert(vendor.driver.closed == 0 && vendor.driver.detached == 2 && vendor.driver.destroyed == 2);
}

#endif
