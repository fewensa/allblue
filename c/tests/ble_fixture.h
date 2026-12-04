#ifndef ALLBLUE_TEST_BLE_FIXTURE_H
#define ALLBLUE_TEST_BLE_FIXTURE_H
#include <allblue/allblue.h>
#include <assert.h>
#include <stdlib.h>
#include <string.h>

static void target_submitted(void *ctx) {
    ++*(unsigned *)ctx;
}

static void test_targeted_admission(allblue_channel_t *ch) {
    unsigned submitted = 0;
    allblue_write_report_t report = {0};
    report.struct_size = sizeof(report);
    const uint8_t bytes[] = {99};
    for (int step = 0; step < 3; ++step) {
        allblue_prepared_write_t *ticket = NULL;
        assert(allblue_channel_prepare_write(ch, &ticket) == ALLBLUE_OK);
        if (step == 0) assert(allblue_channel_cancel_writes(ch) == ALLBLUE_OK);
        assert(allblue_ble_prepared_write_report(ticket, "ff02", step == 1, ALLBLUE_WRITE_SINGLE_PACKET,
            bytes, sizeof(bytes), target_submitted, &submitted, &report) == ALLBLUE_OK);
        allblue_prepared_write_free(ticket);
        if (step == 0) {
            assert(report.status == ALLBLUE_ERR_CANCELLED && report.unsubmitted_bytes == 1);
        } else {
            assert(report.status == ALLBLUE_OK && report.confirmed_bytes == 1);
            assert(report.confirmation == (step == 1 ? ALLBLUE_WRITE_PEER_ACKNOWLEDGED : ALLBLUE_WRITE_OS_ACCEPTED));
        }
        assert(submitted == (unsigned)(step == 2));
    }
}

static void test_ble_fixture(void) {
    const char *id = getenv("ALLBLUE_FIXTURE_BLE_ID");
    if (!id) return;
    int32_t state = -1;
    assert(allblue_ble_adapter_state(&state) == ALLBLUE_OK && state == 1);
    for (unsigned fallback = 0; fallback <= 1; ++fallback) {
        allblue_ble_open_opts_t opts = {0};
        opts.struct_size = sizeof(opts);
        opts.device_id = id;
        opts.profile = ALLBLUE_BLE_PROFILE_IVT_FF00;
        opts.write_with_response = -1;
        opts.write_mode = ALLBLUE_WRITE_IVT_FF03;
        opts.override_chunk_size = 2;
        opts.preferred_mtu = 247;
        opts.write_stall_timeout_ms = 80;
        opts.ivt_fallback_on_credit_timeout = (uint8_t)fallback;
        allblue_channel_t *ch = NULL;
        assert(allblue_open_ble(&opts, &ch) == ALLBLUE_OK);
        allblue_ble_profile_info_t p;
        assert(allblue_ble_profile_info(ch, &p) == ALLBLUE_OK);
        assert(strncmp(p.flow_uuid, "0000ff03-", 9) == 0);
        uint8_t bytes[512];
        size_t n = 0;
        assert(allblue_ble_read_characteristic(ch, NULL, "ff04", bytes, sizeof(bytes), 1000, &n) == ALLBLUE_OK);
        assert(n == 3 && bytes[0] == 1 && bytes[2] == 3);
        /* The private peer grants seven credits at subscription (14 bytes). */
        allblue_status_t status = allblue_channel_write(ch, (const uint8_t*)"abcdefghijklmnopq", 17, ALLBLUE_WRITE_IVT_FF03);
        assert(status == (fallback ? ALLBLUE_OK : ALLBLUE_ERR_TIMEOUT));
        test_targeted_admission(ch);
        allblue_channel_free(ch);
    }
}
#endif
