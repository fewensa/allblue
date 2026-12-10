#ifndef ALLBLUE_OHOS_H
#define ALLBLUE_OHOS_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Independent OHOS host ABI. Core C ABI stays at version 1. */
#define ALLBLUE_OHOS_HOST_ABI_VERSION 1u

typedef enum allblue_ohos_operation_t {
    ALLBLUE_OHOS_PROBE = 1,
    ALLBLUE_OHOS_ACCESS = 2,
    ALLBLUE_OHOS_CLOSE = 3,
    ALLBLUE_OHOS_CANCEL = 4,
    ALLBLUE_OHOS_SCAN_NEXT = 5,

    ALLBLUE_OHOS_BLE_STATE = 16,
    ALLBLUE_OHOS_BLE_LIST = 17,
    ALLBLUE_OHOS_BLE_SCAN = 18,
    ALLBLUE_OHOS_BLE_CONNECT = 19,
    ALLBLUE_OHOS_BLE_SERVICES = 20,
    ALLBLUE_OHOS_BLE_MTU = 21,
    ALLBLUE_OHOS_BLE_SUBSCRIBE = 22,
    ALLBLUE_OHOS_BLE_NOTIFY_NEXT = 23,
    ALLBLUE_OHOS_BLE_READ = 24,
    ALLBLUE_OHOS_BLE_WRITE = 25,
    ALLBLUE_OHOS_BLE_RSSI = 26,

    ALLBLUE_OHOS_CLASSIC_LIST = 32,
    ALLBLUE_OHOS_CLASSIC_SCAN = 33,
    ALLBLUE_OHOS_CLASSIC_PAIR = 34,
    ALLBLUE_OHOS_CLASSIC_CONNECT = 35,
    ALLBLUE_OHOS_CLASSIC_READ = 36,
    ALLBLUE_OHOS_CLASSIC_WRITE = 37,

    ALLBLUE_OHOS_USB_LIST = 48,
    ALLBLUE_OHOS_USB_RIGHT = 49,
    ALLBLUE_OHOS_USB_CONNECT = 50,
    ALLBLUE_OHOS_USB_CLAIM = 51,
    ALLBLUE_OHOS_USB_RELEASE = 52,
    ALLBLUE_OHOS_USB_CONTROL = 53,
    ALLBLUE_OHOS_USB_BULK = 54,
    ALLBLUE_OHOS_USB_INTERRUPT = 55,
    ALLBLUE_OHOS_USB_SET_CONFIGURATION = 56,

    ALLBLUE_OHOS_SERIAL_LIST = 64,
    ALLBLUE_OHOS_SERIAL_OPEN = 65,
    ALLBLUE_OHOS_SERIAL_READ = 66,
    ALLBLUE_OHOS_SERIAL_WRITE = 67,
    ALLBLUE_OHOS_SERIAL_CONTROL = 68,

    ALLBLUE_OHOS_NET_BIND_PROCESS = 80,
    ALLBLUE_OHOS_NET_WIFI_INFO = 81,
    ALLBLUE_OHOS_NET_UNBIND_PROCESS = 82,
} allblue_ohos_operation_t;

/* PROBE returns a mask of the available runtime implementations. */
#define ALLBLUE_OHOS_CAP_BLE              (1u << 0)
#define ALLBLUE_OHOS_CAP_CLASSIC          (1u << 1)
#define ALLBLUE_OHOS_CAP_USB              (1u << 2)
#define ALLBLUE_OHOS_CAP_USB_INTERRUPT    (1u << 3)
#define ALLBLUE_OHOS_CAP_NATIVE_SERIAL    (1u << 4)
#define ALLBLUE_OHOS_CAP_NETWORK          (1u << 5)

typedef struct allblue_ohos_request_t {
    size_t struct_size;
    uint32_t operation;
    uint32_t timeout_ms;
    uint64_t handle;
    uint32_t flags;
    uint32_t arg0;
    uint32_t arg1;
    uint32_t arg2;
    uint64_t arg3;
    const char *text;
    size_t text_len;
    const uint8_t *data;
    size_t data_len;
    size_t read_limit;
    uint8_t uuid[16];
} allblue_ohos_request_t;

/* Invoke emit at most once, on the calling thread, before dispatch returns.
 * The receiver copies uuid (if non-null, 16 bytes) and data during emit.
 * Status-only operations omit emit. Numeric replies put their value in value.
 */
typedef void (*allblue_ohos_emit_fn)(void *context, int64_t value,
    const uint8_t *uuid, const uint8_t *data, size_t data_len);

typedef int32_t (*allblue_ohos_dispatch_fn)(void *context,
    const allblue_ohos_request_t *request, allblue_ohos_emit_fn emit, void *emit_context);

typedef struct allblue_ohos_host_vtable_t {
    size_t struct_size;
    uint32_t abi_version;
    void *context;
    allblue_ohos_dispatch_fn dispatch;
} allblue_ohos_host_vtable_t;

/* Returns an ALLBLUE_* status. Core and HID each export this entry point on
 * OHOS. Register with each loaded library using its specific dlsym handle.
 * The library copies the known prefix of the table. The first valid
 * registration wins. Keep dispatch and context alive until process exit.
 * Dispatch can be called concurrently from native worker threads. Keep the
 * ArkTS thread available to service calls. Never retain request pointers.
 */
int32_t allblue_ohos_register_host(const allblue_ohos_host_vtable_t *host);

/*
 * Protocol v1
 *
 * Dispatch returns the signed status values in allblue.h. Unknown operations
 * return UNSUPPORTED. Respect timeout_ms (0 means do not wait). Emit no data
 * on error. Use TIMEOUT for an empty read or event queue and DISCONNECTED for
 * link loss/removal. Use PERMISSION or BUSY for OS-denied USB interfaces.
 * Input slices are length-delimited (UTF-8 for text). UUIDs use RFC 4122 byte
 * order. A successful open/start emits a positive opaque handle in value.
 * CANCEL interrupts pending operations without releasing the handle. CLOSE
 * releases the handle, wakes operations and is safe after disconnection.
 * Reject any subsequent request with a closed handle. Do not reuse handle IDs.
 * List and metadata replies emit UTF-8 JSON. Array entries and named fields
 * below are the v1 schema. Optional fields may be absent or null. UUID text
 * is canonical 128-bit UUID format. Descriptive text can contain NUL.
 *
 * PROBE: value=capabilities (above).
 * ACCESS: arg0=allblue_transport_t (6=HID), arg1=allblue_access_operation_t,
 *   flags bit 0=interactive, text=optional target ID; value=allblue_access_state_t.
 * SCAN_NEXT: handle=scan; value=0 upsert, 1 remove, 2 complete.
 *   Emit one BLE/Classic JSON record for upsert or remove.
 *
 * BLE_STATE: value=0 unknown, 1 unavailable, 2 unauthorized, 3 powered off,
 *   4 powered on. BLE_LIST: JSON array of records with id, name?, address?,
 *   local_name?, rssi?, connectable?, tx_power_level?, service_uuids?,
 *   manufacturer_data? (array of [company ID, byte array]), service_data?
 *   (array of [UUID, byte array]). BLE_SCAN starts discovery.
 * BLE_CONNECT: text=device ID, arg0=preferred ATT MTU (0=default).
 * BLE_SERVICES: JSON array of {uuid, characteristics:[{uuid, read?, write?,
 *   write_without_response?, notify?, indicate?}]}.
 * BLE_MTU: value=ATT MTU. BLE_SUBSCRIBE: text=service UUID, uuid=characteristic.
 * BLE_NOTIFY_NEXT: emit characteristic UUID and raw notification data.
 * BLE_READ: text=service UUID, uuid=characteristic; emit raw value up to read_limit bytes.
 * BLE_WRITE: text=service UUID, uuid=characteristic, flags bit 0=with response, data=value;
 *   value=accepted length. Complete with-response writes after GATT acknowledgement.
 * BLE_RSSI: value=signed RSSI.
 *
 * CLASSIC_LIST: bonded/cached devices, JSON array of {id, name?, paired?,
 *   rssi?, class_of_device?, spp_uuids?}. CLASSIC_SCAN starts discovery.
 * CLASSIC_PAIR: text=device ID. CLASSIC_CONNECT: text=device ID, uuid=SPP
 *   UUID, arg0=RFCOMM channel (0=auto), flags bit 0=secure.
 * CLASSIC_READ/WRITE: stream operations (see below).
 *
 * USB_LIST: JSON array of {id, vid, pid, name?, manufacturer?, serial_number?,
 *   release_number?, interfaces:[{number, alternate, class, subclass?,
 *   protocol?, configuration?, endpoints:[{address, kind, max_packet_size}]}]}.
 *   kind is the USB transfer type (0 control, 1 isochronous, 2 bulk, 3 interrupt).
 *   configuration is bConfigurationValue (default 1).
 * USB_RIGHT: text=device ID, flags bit 0=interactive; OK means authorized.
 * USB_CONNECT: text=device ID. USB_CLAIM: arg0=interface, arg1=alternate;
 *   claim the interface and select the alternate setting. USB_RELEASE:
 *   arg0=interface. USB_SET_CONFIGURATION: arg0=bConfigurationValue.
 * USB_CONTROL: arg0=bmRequestType, arg1=bRequest, arg2=wValue, arg3=wIndex.
 * USB_BULK/USB_INTERRUPT: arg0=endpoint address. All USB transfers use
 *   read_limit for IN length and data for OUT. IN emits data (including
 *   zero-length packets), OUT emits accepted byte count in value.
 *
 * SERIAL_LIST: JSON array of {id, name?, vid?, pid?, serial_number?}.
 * SERIAL_OPEN: text=port ID, arg0=baud, arg1=data bits (5..8), arg2=parity
 *   (0 none, 1 odd, 2 even), arg3=stop bits (1 or 2), flags=flow control
 *   (0 none, 1 hardware, 2 software). SERIAL_READ/WRITE: stream operations.
 * SERIAL_CONTROL: arg0=0 flush, 1 break, 2 DTR, 3 RTS, 4 CTS, 5 DSR,
 *   6 DCD, 7 RI; arg1=0/1 for output lines; value=0/1 for input lines.
 * Stream reads emit bytes up to read_limit; writes emit the accepted count.
 *
 * NET_BIND_PROCESS: arg3=OHOS netId (positive); emit an owned lease handle.
 * NET_UNBIND_PROCESS: handle=lease; restore the previous process binding.
 *   Return BUSY from NET_BIND_PROCESS if another lease owns the binding.
 * NET_WIFI_INFO: JSON {ssid, bssid?, frequency_mhz?, interface_name?,
 *   interface_index?, local_ip?, network_handle?} for the current association.
 */
#ifdef __cplusplus
}
#endif
#endif
