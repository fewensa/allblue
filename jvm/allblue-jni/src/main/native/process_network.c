#include "net_args.h"

static int process_available(JNIEnv *env) {
    if (core.process_network_release && core.process_network_free) return 1;
    throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "Process network binding is unavailable");
    return 0;
}

jlong NET(processAcquire)(JNIEnv *env, jclass type, jbyteArray name, jlong index,
        jbyteArray local_ip, jlong handle) {
    if (!process_available(env)) return 0;
    if (!core.process_network_acquire) {
        throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "Selected process network binding is unavailable");
        return 0;
    }
    net_args args = {env, NULL};
    allblue_network_binding_t value = {0};
    const allblue_network_binding_t *binding = net_bind(&args, &value, name, index, local_ip, handle);
    struct allblue_process_network_lease_t *lease = NULL;
    if (!(*env)->ExceptionCheck(env)) check(env, core.process_network_acquire(binding, &lease), 0);
    net_done(&args);
    return TOKEN(lease);
}

jlong NET(processAcquireWifi)(JNIEnv *env, jclass type, jbyteArray ssid, jboolean prefix,
        jbyteArray passphrase, jint security, jboolean persistent, jlong timeout, jboolean interactive) {
    if (!process_available(env)) return 0;
    if (!core.process_network_acquire_wifi) {
        throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "Wi-Fi process network binding is unavailable");
        return 0;
    }
    net_args args = {env, NULL};
    allblue_wifi_config_t wifi = {0};
    wifi.struct_size = sizeof(wifi);
    wifi.ssid = net_bytes(&args, ssid, 1, NULL);
    wifi.match_prefix = prefix;
    wifi.passphrase = net_bytes(&args, passphrase, 1, NULL);
    wifi.security = security;
    wifi.persistent = persistent;
    wifi.timeout_ms = (uint32_t)timeout;
    struct allblue_process_network_lease_t *lease = NULL;
    if (!(*env)->ExceptionCheck(env)) check(env, core.process_network_acquire_wifi(&wifi, interactive, &lease), 0);
    net_done(&args);
    return TOKEN(lease);
}

void NET(processRelease)(JNIEnv *env, jclass type, jlong lease) {
    REQUIRE_NET(env, process_network_release, );
    check(env, core.process_network_release(HANDLE(struct allblue_process_network_lease_t, lease)), 0);
}

void NET(processFree)(JNIEnv *env, jclass type, jlong lease) {
    if (core.process_network_free) core.process_network_free(HANDLE(struct allblue_process_network_lease_t, lease));
}
