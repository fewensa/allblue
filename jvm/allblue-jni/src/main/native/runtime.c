#include "bridge.h"
#include <stddef.h>
#ifdef _WIN32
#include <windows.h>
typedef HMODULE library_handle;
#else
#include <dlfcn.h>
typedef void *library_handle;
#endif

JavaVM *vm;
core_api core;
hid_api hid;
jclass record_class, bytes_class;
jmethodID net_receive, net_complete;
jmethodID advertisement_method, manufacturer_method, service_data_method;
static jclass failure_class;
static jmethodID failure_ctor;
jmethodID record_ctor, packet_method, detail_method, complete_method, received_packet_method, state_method, device_method, flow_method;

static jclass retain_class(JNIEnv *env, const char *name) {
    jclass local = (*env)->FindClass(env, name);
    if (!local) return NULL;
    jclass global = (*env)->NewGlobalRef(env, local);
    (*env)->DeleteLocalRef(env, local);
    return global;
}

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *machine, void *reserved) {
    JNIEnv *env;
    vm = machine;
    if ((*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6) != JNI_OK) return JNI_ERR;
    if (!(record_class = retain_class(env, "io/allblue/jni/DeviceRecord"))) return JNI_ERR;
    if (!(bytes_class = retain_class(env, "[B"))) return JNI_ERR;
    if (!(failure_class = retain_class(env, "io/allblue/jni/NativeFailure"))) return JNI_ERR;
    jclass events = (*env)->FindClass(env, "io/allblue/jni/Events");
    if (!events) return JNI_ERR;
#define METHOD(slot, type, name, signature) \
    if (!(slot = (*env)->GetMethodID(env, type, name, signature))) return JNI_ERR
    jclass net_listener = (*env)->FindClass(env, "io/allblue/jni/NetNative$Listener");
    if (!net_listener) return JNI_ERR;
    METHOD(net_receive, net_listener, "receive", "([[B[J[B[[B[[B)V");
    METHOD(net_complete, net_listener, "finished", "(I[B)V");
    (*env)->DeleteLocalRef(env, net_listener);
    METHOD(record_ctor, record_class, "<init>", "([[B[I[B[[B)V");
    METHOD(advertisement_method, record_class, "advertisement", "([B[BI)V");
    METHOD(manufacturer_method, record_class, "manufacturer", "(I[B)V");
    METHOD(service_data_method, record_class, "serviceData", "([B[B)V");
    METHOD(failure_ctor, failure_class, "<init>", "(I[B)V");
    METHOD(packet_method, events, "packet", "(I[B)V");
    METHOD(received_packet_method, events, "receivedPacket", "([BLjava/lang/String;Ljava/lang/String;)V");
    METHOD(detail_method, events, "receivedPacket", "([BLjava/lang/String;Ljava/lang/String;ILjava/lang/String;ILjava/lang/String;)V");
    METHOD(complete_method, events, "complete", "()V");
    METHOD(state_method, events, "state", "(I)V");
    METHOD(flow_method, events, "flow", "([B)J");
    METHOD(device_method, events, "device", "(Lio/allblue/jni/DeviceRecord;)V");
    (*env)->DeleteLocalRef(env, events);
    return JNI_VERSION_1_6;
}

void raise_java(JNIEnv *env, const char *type, const char *message) {
    if ((*env)->ExceptionCheck(env)) return;
    jclass klass = (*env)->FindClass(env, type);
    if (klass) {
        (*env)->ThrowNew(env, klass, message);
        (*env)->DeleteLocalRef(env, klass);
    }
}

void *allocate(JNIEnv *env, size_t count) {
    void *ptr = calloc(1, count ? count : 1);
    if (!ptr) raise_java(env, "java/lang/OutOfMemoryError", "Native buffer");
    return ptr;
}

jbyteArray bytes(JNIEnv *env, const void *data, size_t length) {
    if (length > INT_MAX) {
        raise_java(env, "java/lang/IllegalArgumentException", "Array exceeds Java limits");
        return NULL;
    }
    jbyteArray array = (*env)->NewByteArray(env, (jsize)length);
    if (array && length) (*env)->SetByteArrayRegion(env, array, 0, (jsize)length, data);
    return array;
}

char *copy_array(JNIEnv *env, jbyteArray array, int string) {
    if (!array) {
        raise_java(env, "java/lang/NullPointerException", "Missing byte array");
        return NULL;
    }
    jsize n = (*env)->GetArrayLength(env, array);
    char *data = allocate(env, (size_t)n + 1);
    if (data && n) (*env)->GetByteArrayRegion(env, array, 0, n, (jbyte *)data);
    if (data && string && memchr(data, 0, (size_t)n))
        raise_java(env, "java/lang/IllegalArgumentException", "Embedded NUL in native string");
    if ((*env)->ExceptionCheck(env)) { free(data); return NULL; }
    return data;
}

int check(JNIEnv *env, int status, int is_hid) {
    if (!status) return 1;
    const char *msg = is_hid ? hid.last_error_message() : core.last_error_message();
    throw_status(env, status, msg ? msg : "Native operation failed");
    return 0;
}

void throw_status(JNIEnv *env, int status, const char *msg) {
    jbyteArray text = bytes(env, msg, strlen(msg));
    if (text && !(*env)->ExceptionCheck(env)) {
        jthrowable error = (*env)->NewObject(env, failure_class, failure_ctor, status, text);
        if (error) {
            (*env)->Throw(env, error);
            (*env)->DeleteLocalRef(env, error);
        }
        (*env)->DeleteLocalRef(env, text);
    }
}

static library_handle open_library(const char *path) {
#ifdef _WIN32
    int n = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, path, -1, NULL, 0);
    if (!n) return NULL;
    wchar_t *wide = calloc((size_t)n, sizeof(*wide));
    if (!wide) return NULL;
    MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, path, -1, wide, n);
    library_handle lib = LoadLibraryW(wide);
    free(wide);
    return lib;
#else
    return dlopen(path, RTLD_NOW | RTLD_LOCAL);
#endif
}

static int find_symbol(library_handle lib, const char *name, void *dest, size_t size) {
#ifdef _WIN32
    FARPROC pointer = GetProcAddress(lib, name);
#else
    void *pointer = dlsym(lib, name);
#endif
    if (!pointer || sizeof(pointer) != size) return 0;
    memcpy(dest, &pointer, size);
    return 1;
}

typedef struct {
    uint16_t offset;
    uint16_t size;
} symbol_field;

_Static_assert(sizeof(core_api) <= UINT16_MAX && sizeof(hid_api) <= UINT16_MAX,
               "Symbol table offsets must fit uint16_t");

static int bind_symbols(JNIEnv *env, library_handle lib, void *api,
                        const char *names, const symbol_field *fields,
                        size_t count, int required) {
    unsigned char *fields_base = api;
    for (size_t i = 0; i < count; ++i) {
        if (!find_symbol(lib, names, fields_base + fields[i].offset, fields[i].size) && required) {
            raise_java(env, "java/lang/UnsatisfiedLinkError", names);
            return 0;
        }
        names += strlen(names) + 1;
    }
    return 1;
}

#define OPTIONAL_HID_SYMBOLS(X) \
    X(is_discovering) \
    X(watch_discovery_state) \
    X(discovery_state_next) \
    X(discovery_state_stop) \
    X(discovery_state_free) \
    X(open_control_new) \
    X(open_control_cancel) \
    X(open_control_free) \
    X(open_with_control) \
    X(open_android_fd) \
    X(open_android_fd_with_control) \
    X(discover_status) \
    X(prepare_output_write) \
    X(prepared_output_write_report) \
    X(prepared_write_free) \
    X(cancel_writes)

#define OPTIONAL_CORE_SYMBOLS(X) \
    X(channel_watch_packets) \
    X(open_custom_v2) \
    X(custom_sink_disconnect) \
    X(device_usb_interfaces) \
    X(classic_show_accessory_picker) \
    X(classic_watch_accessories) \
    X(classic_accessory_next) \
    X(classic_accessory_stop) \
    X(classic_accessory_free) \
    X(usb_watch_hotplug) \
    X(usb_hotplug_next) \
    X(usb_hotplug_close) \
    X(open_with_options) \
    X(discover_watcher_open_with_access) \
    X(request_access) \
    X(request_access_with_pairing_dialog) \
    X(pairing_dialog_new) \
    X(pairing_dialog_take) \
    X(pairing_dialog_reply) \
    X(pairing_prompt_free) \
    X(pairing_dialog_cancel) \
    X(pairing_dialog_free) \
    X(access_status) \
    X(supported_transports) \
    X(access_result_status) \
    X(access_result_message) \
    X(access_result_endpoint) \
    X(access_result_free) \
    X(open_control_new) \
    X(open_control_remaining) \
    X(open_control_cancel) \
    X(open_control_free) \
    X(open_tcp) \
    X(open_udp) \
    X(discover_net) \
    X(net_interfaces) \
    X(net_accept_udp) \
    X(discover_net_with_access) \
    X(channel_watch_packet_details) \
    X(channel_terminal_error) \
    X(channel_write_report_v2) \
    X(channel_cancel_writes) \
    X(channel_prepare_write) \
    X(prepared_write_report) \
    X(prepared_write_free) \
    X(channel_disconnect_reason) \
    X(channel_disconnect_diagnostic) \
    X(ble_write_characteristic) \
    X(ble_prepared_write_report) \
    X(is_discovering) \
    X(watch_discovery_state) \
    X(discovery_state_next) \
    X(discovery_state_stop) \
    X(discovery_state_free) \
    X(ble_adapter_state) \
    X(ble_mtu) \
    X(ble_profile_info) \
    X(ble_read_characteristic) \
    X(ble_watch_adapter_state) \
    X(ble_watch_mtu) \
    X(ble_adapter_state_next) \
    X(ble_mtu_next) \
    X(ble_observer_cancel) \
    X(ble_observer_free) \
    X(discover_classic) \
    X(device_ble_advertisement) \
    X(device_ble_service_data) \
    X(device_ble_manufacturer_record) \
    X(net_service_instance_name) \
    X(channel_net_info) \
    X(wifi_cancellation_new) \
    X(wifi_cancel) \
    X(wifi_cancellation_free) \
    X(wifi_access_point_radio) \
    X(wifi_info_radio) \
    X(wifi_scan) \
    X(wifi_current) \
    X(wifi_connect) \
    X(wifi_session_close) \
    X(wifi_session_watch_state) \
    X(wifi_state_next) \
    X(wifi_state_cancel) \
    X(wifi_state_free) \
    X(process_network_acquire) \
    X(process_network_acquire_wifi) \
    X(process_network_release) \
    X(process_network_free)

#define HID_NAME(n) "allblue_hid_" #n "\0"
#define CORE_NAME(n) "allblue_" #n "\0"
#define HID_FIELD(n) {offsetof(hid_api, n), sizeof(((hid_api *)0)->n)},
#define CORE_FIELD(n) {offsetof(core_api, n), sizeof(((core_api *)0)->n)},

static const char hid_required_names[] = HID_SYMBOLS(HID_NAME);
static const char hid_optional_names[] = OPTIONAL_HID_SYMBOLS(HID_NAME);
static const char core_required_names[] = CORE_SYMBOLS(CORE_NAME);
static const char core_optional_names[] = OPTIONAL_CORE_SYMBOLS(CORE_NAME);
static const symbol_field hid_required[] = {HID_SYMBOLS(HID_FIELD)};
static const symbol_field hid_optional[] = {OPTIONAL_HID_SYMBOLS(HID_FIELD)};
static const symbol_field core_required[] = {CORE_SYMBOLS(CORE_FIELD)};
static const symbol_field core_optional[] = {OPTIONAL_CORE_SYMBOLS(CORE_FIELD)};

#define BIND_GROUP(which, required) \
    bind_symbols(env, lib, &api, which##_names, which, sizeof(which) / sizeof(which[0]), required)

JNIEXPORT void JNICALL Java_io_allblue_jni_NativeLibraryLoader_bind(
        JNIEnv *env, jclass type, jbyteArray path, jboolean is_hid) {
    char *name = copy_array(env, path, 1);
    if (!name) return;
    library_handle lib = open_library(name);
    free(name);
    if (!lib) {
        raise_java(env, "java/lang/UnsatisfiedLinkError", "Cannot load resolved ALLBlue library");
        return;
    }
    if (is_hid) {
        hid_api api = {0};
        if (!BIND_GROUP(hid_required, 1)) goto failed;
        BIND_GROUP(hid_optional, 0);
        hid = api;
    } else {
        core_api api = {0};
        if (!BIND_GROUP(core_required, 1)) goto failed;
        if (api.abi_version() != ALLBLUE_ABI_VERSION) {
            raise_java(env, "java/lang/UnsatisfiedLinkError", "Unsupported ALLBlue ABI");
            goto failed;
        }
        // Older ABI v1 releases retain the original byte-stream methods.
        BIND_GROUP(core_optional, 0);
        core = api;
    }
    return;
failed:
#ifdef _WIN32
    FreeLibrary(lib);
#else
    dlclose(lib);
#endif
}

#undef BIND_GROUP
