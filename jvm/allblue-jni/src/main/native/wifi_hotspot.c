#include "net_args.h"

static int has_listener(JNIEnv *env, jobject listener) {
    if (listener) return 1;
    raise_java(env, "java/lang/NullPointerException", "Missing hotspot listener");
    return 0;
}

void NET(scan)(JNIEnv *env, jclass type, jlong timeout, jobject listener) {
    REQUIRE_NET(env, wifi_scan, );
    if (!has_listener(env, listener)) return;
    net_sync ctx = {env, listener};
    int status = core.wifi_scan((uint32_t)timeout, net_point, &ctx);
    if (!(*env)->ExceptionCheck(env)) check(env, status, 0);
}

void NET(current)(JNIEnv *env, jclass type, jobject listener) {
    REQUIRE_NET(env, wifi_current, );
    if (!has_listener(env, listener)) return;
    net_sync ctx = {env, listener};
    int status = core.wifi_current(net_info, &ctx);
    if (!(*env)->ExceptionCheck(env)) check(env, status, 0);
}

jlong NET(connect)(JNIEnv *env, jclass type, jbyteArray ssid, jboolean prefix, jbyteArray passphrase,
        jint security, jboolean persistent, jlong timeout, jlong cancellation, jobject listener) {
    if (security == NET_WIFI_SECURITY_UNSUPPORTED) {
        throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "Unsupported Wi-Fi security");
        return 0;
    }
    REQUIRE_NET(env, wifi_connect, 0);
    REQUIRE_NET(env, wifi_session_close, 0);
    if (!has_listener(env, listener)) return 0;
    net_args args = {env, NULL};
    net_sync ctx = {env, listener};
    allblue_wifi_config_t o = {0};
    o.struct_size = sizeof(o);
    o.ssid = net_bytes(&args, ssid, 1, NULL);
    o.match_prefix = prefix;
    o.passphrase = net_bytes(&args, passphrase, 1, NULL);
    o.cancellation = HANDLE(allblue_wifi_cancellation_t, cancellation);
    o.security = security;
    o.persistent = persistent;
    o.timeout_ms = (uint32_t)timeout;
    allblue_wifi_session_t *session = NULL;
    if (!(*env)->ExceptionCheck(env)) {
        int status = core.wifi_connect(&o, net_info, &ctx, &session);
        if (!(*env)->ExceptionCheck(env)) check(env, status, 0);
        else if (session) { core.wifi_session_close(session); session = NULL; }
    }
    net_done(&args);
    return TOKEN(session);
}

jlong NET(newCancellation)(JNIEnv *env, jclass type) {
    REQUIRE_NET(env, wifi_cancellation_new, 0);
    return TOKEN(core.wifi_cancellation_new());
}
void NET(cancel)(JNIEnv *env, jclass type, jlong token) {
    core.wifi_cancel(HANDLE(allblue_wifi_cancellation_t, token));
}
void NET(freeCancellation)(JNIEnv *env, jclass type, jlong token) {
    core.wifi_cancellation_free(HANDLE(allblue_wifi_cancellation_t, token));
}

void NET(closeSession)(JNIEnv *env, jclass type, jlong session) {
    REQUIRE_NET(env, wifi_session_close, );
    check(env, core.wifi_session_close(HANDLE(allblue_wifi_session_t, session)), 0);
}

jlong NET(watchState)(JNIEnv *env, jclass type, jlong session) {
    if (!core.wifi_session_watch_state || !core.wifi_state_next ||
        !core.wifi_state_cancel || !core.wifi_state_free) {
        throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "Native hotspot state observation is unavailable");
        return 0;
    }
    allblue_wifi_state_watch_t *watch = NULL;
    if (!check(env, core.wifi_session_watch_state(HANDLE(allblue_wifi_session_t, session), &watch), 0))
        return 0;
    return TOKEN(watch);
}

jint NET(nextState)(JNIEnv *env, jclass type, jlong token) {
    int32_t state = -1;
    int status = core.wifi_state_next(HANDLE(allblue_wifi_state_watch_t, token), UINT32_MAX, &state);
    if (status == ALLBLUE_ERR_TIMEOUT) return -2;
    check(env, status, 0);
    return state;
}

void NET(cancelState)(JNIEnv *env, jclass type, jlong token) {
    core.wifi_state_cancel(HANDLE(allblue_wifi_state_watch_t, token));
}

void NET(freeState)(JNIEnv *env, jclass type, jlong token) {
    core.wifi_state_free(HANDLE(allblue_wifi_state_watch_t, token));
}
