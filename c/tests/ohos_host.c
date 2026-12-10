/* Radio-free end-to-end C ABI test. Link against the OHOS core and HID DSOs. */
#define _POSIX_C_SOURCE 200809L
#include <allblue/allblue.h>
#include <allblue/allblue_hid.h>
#include <allblue/allblue_ohos.h>

#include <assert.h>
#include <dlfcn.h>
#include <stdatomic.h>
#include <string.h>
#include <time.h>

#define SERVICE "0000ff00-0000-1000-8000-00805f9b34fb"
#define WRITE_UUID "0000ff01-0000-1000-8000-00805f9b34fb"
#define REPLY_JSON(json) emit(out, 0, NULL, (const uint8_t *)(json), strlen(json))

static const char usb_devices[] =
    "[{\"id\":\"usb\",\"vid\":123,\"pid\":456,\"name\":\"Printer\",\"interfaces\":["
    "{\"number\":0,\"alternate\":0,\"class\":7,\"endpoints\":["
    "{\"address\":1,\"kind\":2,\"max_packet_size\":64}]},"
    "{\"number\":1,\"alternate\":0,\"class\":3,\"endpoints\":["
    "{\"address\":2,\"kind\":3,\"max_packet_size\":8}]}]}]";
static const uint8_t hid_descriptor[] = {
    0x05, 1, 0x09, 2, 0xa1, 1, 0x75, 8, 0x95, 3, 0x91, 2, 0xc0
};
static atomic_int opens;
static atomic_int closes;
static atomic_int writes;
static atomic_int releases;

static int32_t mock_host(void *context, const allblue_ohos_request_t *r,
                         allblue_ohos_emit_fn emit, void *out) {
    (void)context;
    assert(r->struct_size >= sizeof(*r));
    switch (r->operation) {
    case ALLBLUE_OHOS_PROBE:
        emit(out, ALLBLUE_OHOS_CAP_BLE | ALLBLUE_OHOS_CAP_CLASSIC |
                      ALLBLUE_OHOS_CAP_USB | ALLBLUE_OHOS_CAP_NATIVE_SERIAL |
                      ALLBLUE_OHOS_CAP_NETWORK,
             NULL, NULL, 0);
        return ALLBLUE_OK;
    case ALLBLUE_OHOS_ACCESS:
        emit(out, ALLBLUE_ACCESS_READY, NULL, NULL, 0);
        return ALLBLUE_OK;
    case ALLBLUE_OHOS_BLE_LIST:
    case ALLBLUE_OHOS_CLASSIC_LIST:
        REPLY_JSON("[{\"id\":\"peer\",\"name\":\"Mock\\u0000padding\",\"paired\":true}]");
        return ALLBLUE_OK;
    case ALLBLUE_OHOS_BLE_CONNECT:
    case ALLBLUE_OHOS_CLASSIC_CONNECT:
    case ALLBLUE_OHOS_USB_CONNECT:
    case ALLBLUE_OHOS_SERIAL_OPEN:
    case ALLBLUE_OHOS_NET_BIND_PROCESS:
        emit(out, atomic_fetch_add(&opens, 1) + 1, NULL, NULL, 0);
        return ALLBLUE_OK;
    case ALLBLUE_OHOS_BLE_MTU:
        emit(out, 123, NULL, NULL, 0);
        return ALLBLUE_OK;
    case ALLBLUE_OHOS_BLE_SERVICES:
        REPLY_JSON("[{\"uuid\":\"" SERVICE "\",\"characteristics\":["
                   "{\"uuid\":\"" WRITE_UUID "\",\"write\":true}]}]");
        return ALLBLUE_OK;
    case ALLBLUE_OHOS_SERIAL_LIST:
        REPLY_JSON("[{\"id\":\"port\",\"name\":\"UART\"}]");
        return ALLBLUE_OK;
    case ALLBLUE_OHOS_USB_LIST:
        REPLY_JSON(usb_devices);
        return ALLBLUE_OK;
    case ALLBLUE_OHOS_NET_WIFI_INFO:
        REPLY_JSON("{\"ssid\":\"Mock\",\"network_handle\":101,\"local_ip\":\"127.0.0.1\"}");
        return ALLBLUE_OK;
    case ALLBLUE_OHOS_BLE_NOTIFY_NEXT:
    case ALLBLUE_OHOS_CLASSIC_READ:
    case ALLBLUE_OHOS_SERIAL_READ:
        nanosleep(&(const struct timespec){.tv_nsec = 1000000}, NULL);
        return ALLBLUE_ERR_TIMEOUT;
    case ALLBLUE_OHOS_USB_CONTROL:
        if (r->arg1 == 6 && r->arg2 == 0x2200) {
            emit(out, 0, NULL, hid_descriptor, sizeof(hid_descriptor));
            return ALLBLUE_OK;
        }
        assert(r->arg1 == 9);
        /* A SET_REPORT proves the control fallback was used with API 16 absent. */
        /* fall through */
    case ALLBLUE_OHOS_BLE_WRITE:
    case ALLBLUE_OHOS_CLASSIC_WRITE:
    case ALLBLUE_OHOS_USB_BULK:
    case ALLBLUE_OHOS_SERIAL_WRITE:
        atomic_fetch_add(&writes, 1);
        emit(out, (int64_t)r->data_len, NULL, NULL, 0);
        return ALLBLUE_OK;
    case ALLBLUE_OHOS_USB_RIGHT:
        if (r->text_len == 6 && memcmp(r->text, "denied", 6) == 0)
            return ALLBLUE_ERR_PERMISSION;
        return ALLBLUE_OK;
    case ALLBLUE_OHOS_USB_CLAIM:
    case ALLBLUE_OHOS_CANCEL:
        return ALLBLUE_OK;
    case ALLBLUE_OHOS_USB_RELEASE:
        atomic_fetch_add(&releases, 1);
        return ALLBLUE_OK;
    case ALLBLUE_OHOS_NET_UNBIND_PROCESS:
    case ALLBLUE_OHOS_CLOSE:
        atomic_fetch_add(&closes, 1);
        return ALLBLUE_OK;
    default:
        return ALLBLUE_ERR_UNSUPPORTED;
    }
}

static void check_name(int transport) {
    allblue_device_t *list = NULL;
    size_t count = 0;
    assert(allblue_devices(transport, NULL, NULL, &list, &count) == ALLBLUE_OK);
    assert(count == 1 && strcmp(list[0].name, "Mock") == 0);
    allblue_devices_free(list, count);
}

static void check_channel(allblue_channel_t *channel) {
    const uint8_t data[] = {1, 2, 3};
    size_t written = 0;
    assert(allblue_channel_write_report(channel, data, sizeof(data), 1, &written) == ALLBLUE_OK);
    assert(written == sizeof(data));
    assert(allblue_channel_close(channel) == ALLBLUE_OK);
    allblue_channel_free(channel);
}

static void check_core(const allblue_ohos_host_vtable_t *table) {
    assert(allblue_ohos_register_host(table) == ALLBLUE_OK);
    assert(allblue_ohos_register_host(table) == ALLBLUE_ERR_BUSY);
    assert(allblue_supported_transports() == 0x3e);
    check_name(ALLBLUE_TRANSPORT_BLE);
    check_name(ALLBLUE_TRANSPORT_CLASSIC);

    allblue_channel_t *channel = NULL;
    const allblue_ble_open_opts_t ble = {
        .struct_size = sizeof(ble), .device_id = "peer", .service_uuid = SERVICE,
        .write_uuid = WRITE_UUID, .write_with_response = 1, .connect_timeout_ms = 2000
    };
    assert(allblue_open_ble(&ble, &channel) == ALLBLUE_OK);
    check_channel(channel);

    const allblue_classic_open_opts_t classic = {
        .struct_size = sizeof(classic), .device_id = "peer", .connect_timeout_ms = 2000
    };
    assert(allblue_open_classic(&classic, &channel) == ALLBLUE_OK);
    check_channel(channel);

    const allblue_usb_open_opts_t usb = {
        .struct_size = sizeof(usb), .vid = 123, .pid = 456, .android_fd = -1,
        .interface_number = -1, .in_endpoint = -1, .out_endpoint = -1
    };
    assert(allblue_open_usb(&usb, &channel) == ALLBLUE_OK);
    check_channel(channel);

    const allblue_serial_open_opts_t serial = {
        .struct_size = sizeof(serial), .path = "ohos-serial:port", .android_fd = -1
    };
    allblue_open_control_t *control = NULL;
    assert(allblue_open_control_new(NULL, &control) == ALLBLUE_OK);
    assert(allblue_open_prepared_with_control(ALLBLUE_TRANSPORT_SERIAL, &serial, control, &channel) == ALLBLUE_OK);
    allblue_open_control_free(control);
    check_channel(channel);

    allblue_process_network_lease_t *lease = NULL;
    const allblue_network_binding_t network = {.network_handle = 101};
    assert(allblue_process_network_acquire(&network, &lease) == ALLBLUE_OK);
    assert(allblue_process_network_release(lease) == ALLBLUE_OK);
    allblue_process_network_free(lease);
}

static void check_hid(const allblue_ohos_host_vtable_t *table) {
    void *library = dlopen("liballblue_hid.so", RTLD_NOW | RTLD_LOCAL);
    assert(library);
    void *symbol = dlsym(library, "allblue_ohos_register_host");
    assert(symbol);
    int32_t (*register_hid)(const allblue_ohos_host_vtable_t *);
    _Static_assert(sizeof(register_hid) == sizeof(symbol), "POSIX function pointer size");
    memcpy(&register_hid, &symbol, sizeof(register_hid));
    assert(register_hid(table) == ALLBLUE_OK);

    allblue_hid_info_t *list = NULL;
    size_t count = 0;
    assert(allblue_hid_devices(NULL, NULL, &list, &count) == ALLBLUE_OK);
    assert(count == 1 && list[0].vid == 123 && list[0].pid == 456);
    allblue_hid_device_t *device = NULL;
    assert(allblue_hid_open(list[0].id, &device) == ALLBLUE_OK);
    allblue_hid_devices_free(list, count);
    const uint8_t report[] = {1, 2, 3};
    size_t written = 0;
    assert(allblue_hid_write_output_report(device, 0, report, sizeof(report), &written) == ALLBLUE_OK);
    assert(written == sizeof(report));
    assert(allblue_hid_close(device) == ALLBLUE_OK);
    allblue_hid_free(device);
    dlclose(library);
}

int main(void) {
    const allblue_ohos_host_vtable_t table = {
        .struct_size = sizeof(table),
        .abi_version = ALLBLUE_OHOS_HOST_ABI_VERSION,
        .dispatch = mock_host,
    };
    assert(allblue_abi_version() == 1);
    assert(allblue_ohos_register_host(NULL) == ALLBLUE_ERR_INVALID_ARG);
    check_core(&table);
    check_hid(&table);
    assert(atomic_load(&opens) == 6 && atomic_load(&closes) == 6);
    assert(atomic_load(&releases) == 2 && atomic_load(&writes) == 5);
    return 0;
}
