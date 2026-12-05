#include "bridge.h"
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

static int symbol(JNIEnv *env, library_handle lib, const char *name, void *dest, size_t size) {
    if (find_symbol(lib, name, dest, size)) return 1;
    raise_java(env, "java/lang/UnsatisfiedLinkError", name);
    return 0;
}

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
#define GET_HID(n) if (!symbol(env, lib, "allblue_hid_" #n, &api.n, sizeof(api.n))) goto failed;
        HID_SYMBOLS(GET_HID)
#define OPTIONAL_HID(n) find_symbol(lib, "allblue_hid_" #n, &api.n, sizeof(api.n))
        OPTIONAL_HID(is_discovering);
        OPTIONAL_HID(watch_discovery_state);
        OPTIONAL_HID(discovery_state_next);
        OPTIONAL_HID(discovery_state_stop);
        OPTIONAL_HID(discovery_state_free);
        OPTIONAL_HID(open_control_new);
        OPTIONAL_HID(open_control_cancel);
        OPTIONAL_HID(open_control_free);
        OPTIONAL_HID(open_with_control);
        OPTIONAL_HID(open_android_fd);
        OPTIONAL_HID(open_android_fd_with_control);
        OPTIONAL_HID(discover_status);
        OPTIONAL_HID(prepare_output_write);
        OPTIONAL_HID(prepared_output_write_report);
        OPTIONAL_HID(prepared_write_free);
        OPTIONAL_HID(cancel_writes);
#undef OPTIONAL_HID
        hid = api;
    } else {
        core_api api = {0};
#define GET_CORE(n) if (!symbol(env, lib, "allblue_" #n, &api.n, sizeof(api.n))) goto failed;
        CORE_SYMBOLS(GET_CORE)
        if (api.abi_version() != ALLBLUE_ABI_VERSION) {
            raise_java(env, "java/lang/UnsatisfiedLinkError", "Unsupported ALLBlue ABI");
            goto failed;
        }
        // Older ABI v1 releases still support the original byte-stream methods.
        find_symbol(lib, "allblue_channel_watch_packets", &api.channel_watch_packets, sizeof(api.channel_watch_packets));
        // Network entry points were added to ABI v1. Older libraries can still open other transports.
#define OPTIONAL(n) find_symbol(lib, "allblue_" #n, &api.n, sizeof(api.n))
        OPTIONAL(open_custom_v2);
        OPTIONAL(custom_sink_disconnect);
        OPTIONAL(device_usb_interfaces);
        OPTIONAL(classic_show_accessory_picker);
    OPTIONAL(classic_watch_accessories);
    OPTIONAL(classic_accessory_next);
    OPTIONAL(classic_accessory_stop);
    OPTIONAL(classic_accessory_free);
    OPTIONAL(usb_watch_hotplug);
        OPTIONAL(usb_hotplug_next);
        OPTIONAL(usb_hotplug_close);
        OPTIONAL(open_with_options);
        OPTIONAL(discover_watcher_open_with_access);
        OPTIONAL(request_access);
        OPTIONAL(request_access_with_pairing_dialog);
        OPTIONAL(pairing_dialog_new);
        OPTIONAL(pairing_dialog_take);
        OPTIONAL(pairing_dialog_reply);
        OPTIONAL(pairing_prompt_free);
        OPTIONAL(pairing_dialog_cancel);
        OPTIONAL(pairing_dialog_free);
        OPTIONAL(access_status);
        OPTIONAL(access_result_status);
        OPTIONAL(access_result_endpoint);
        OPTIONAL(access_result_free);
        OPTIONAL(open_control_new);
        OPTIONAL(open_control_remaining);
        OPTIONAL(open_control_cancel);
        OPTIONAL(open_control_free);
        OPTIONAL(open_tcp);
        OPTIONAL(open_udp);
        OPTIONAL(discover_net);
        OPTIONAL(net_interfaces);
        OPTIONAL(net_accept_udp);
        OPTIONAL(discover_net_with_access);
        OPTIONAL(channel_watch_packet_details);
        OPTIONAL(channel_terminal_error);
        OPTIONAL(channel_write_report_v2);
        OPTIONAL(channel_cancel_writes);
        OPTIONAL(channel_prepare_write);
        OPTIONAL(prepared_write_report);
        OPTIONAL(prepared_write_free);
        OPTIONAL(channel_disconnect_reason);
        OPTIONAL(channel_disconnect_diagnostic);
        OPTIONAL(ble_write_characteristic);
        OPTIONAL(ble_prepared_write_report);
        OPTIONAL(is_discovering);
        OPTIONAL(watch_discovery_state);
        OPTIONAL(discovery_state_next);
        OPTIONAL(discovery_state_stop);
        OPTIONAL(discovery_state_free);

        OPTIONAL(ble_adapter_state);
        OPTIONAL(ble_mtu);
        OPTIONAL(ble_profile_info);
        OPTIONAL(ble_read_characteristic);
        OPTIONAL(ble_watch_adapter_state);
        OPTIONAL(ble_watch_mtu);
        OPTIONAL(ble_adapter_state_next);
        OPTIONAL(ble_mtu_next);
        OPTIONAL(ble_observer_cancel);
        OPTIONAL(ble_observer_free);
        OPTIONAL(discover_classic);
        OPTIONAL(device_ble_advertisement);
        OPTIONAL(device_ble_service_data);
        OPTIONAL(device_ble_manufacturer_record);
        OPTIONAL(net_service_instance_name);
        OPTIONAL(channel_net_info);
        OPTIONAL(wifi_cancellation_new);
        OPTIONAL(wifi_cancel);
        OPTIONAL(wifi_cancellation_free);
        OPTIONAL(wifi_access_point_radio);
        OPTIONAL(wifi_info_radio);
        OPTIONAL(wifi_scan);
        OPTIONAL(wifi_current);
        OPTIONAL(wifi_connect);
        OPTIONAL(wifi_session_close);
        OPTIONAL(wifi_session_watch_state);
        OPTIONAL(wifi_state_next);
        OPTIONAL(wifi_state_cancel);
        OPTIONAL(wifi_state_free);
        OPTIONAL(process_network_acquire);
        OPTIONAL(process_network_acquire_wifi);
        OPTIONAL(process_network_release);
        OPTIONAL(process_network_free);
#undef OPTIONAL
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
