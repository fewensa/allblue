#include "net_args.h"

static const allblue_wifi_config_t *wifi_options(net_args *args, allblue_wifi_config_t *wifi,
        jbyteArray ssid, jboolean prefix, jbyteArray passphrase, jint security, jboolean persistent, jlong timeout) {
    if (!ssid) return NULL;
    wifi->struct_size = sizeof(*wifi);
    wifi->ssid = net_bytes(args, ssid, 1, NULL);
    wifi->match_prefix = prefix;
    wifi->passphrase = net_bytes(args, passphrase, 1, NULL);
    wifi->security = security;
    wifi->persistent = persistent;
    wifi->timeout_ms = (uint32_t)timeout;
    return wifi;
}

static jlong tcp_endpoint_operation(JNIEnv *env, jclass type, jbyteArray host, jint port, jlong timeout, jboolean no_delay,
        jboolean keepalive, jint idle, jint interval, jint retries, jint receive, jint send, jint capacity, jint overflow,
        jbyteArray name, jlong index, jbyteArray local_ip, jlong handle,
        jbyteArray ssid, jboolean prefix, jbyteArray passphrase, jint security, jboolean persistent, jlong wifi_timeout, jlong control, jboolean interactive, jint operation) {
    if (operation == 0) { REQUIRE_NET(env, open_tcp, 0); }
    net_args args = {env, NULL};
    allblue_network_binding_t binding;
    allblue_tcp_endpoint_t o = {0};
    o.struct_size = sizeof(o);
    o.host = net_bytes(&args, host, 1, NULL);
    o.port = (uint16_t)port;
    o.connect_timeout_ms = (uint32_t)timeout;
    o.enable_nagle = !no_delay;
    o.disable_keepalive = !keepalive;
    o.keepalive_idle_secs = (uint32_t)idle;
    o.keepalive_interval_secs = (uint32_t)interval;
    o.keepalive_retries = (uint32_t)retries;
    o.read_buffer_capacity = (size_t)capacity;
    o.overflow_policy = (size_t)overflow;
    o.recv_buffer_size = (size_t)receive;
    o.send_buffer_size = (size_t)send;
    o.bind = net_bind(&args, &binding, name, index, local_ip, handle);
    allblue_wifi_config_t wifi = {0};
    o.wifi = wifi_options(&args, &wifi, ssid, prefix, passphrase, security, persistent, wifi_timeout);
    jlong result = 0;
    if (!(*env)->ExceptionCheck(env)) {
        channel *ch = operation ? NULL : allocate(env, sizeof(*ch));
        if (operation || ch) result = endpoint_operation(env, 5, &o, control, interactive, operation, ch);
        if (!result) free(ch);
    }
    net_done(&args);
    return result;
}


jlong NET(openTcpWifi)(JNIEnv *env, jclass type, jbyteArray host, jint port, jlong timeout, jboolean no_delay,
        jboolean keepalive, jint idle, jint interval, jint retries, jint receive, jint send, jint capacity, jint overflow,
        jbyteArray name, jlong index, jbyteArray local_ip, jlong handle,
        jbyteArray ssid, jboolean prefix, jbyteArray passphrase, jint security, jboolean persistent, jlong wifi_timeout, jlong control, jboolean interactive) {
    return tcp_endpoint_operation(env, type, host, port, timeout, no_delay, keepalive, idle, interval, retries, receive, send, capacity, overflow,
            name, index, local_ip, handle,
            ssid, prefix, passphrase, security, persistent, wifi_timeout, control, interactive, 0);
}

jlong NET(tcpEndpointOperation)(JNIEnv *env, jclass type, jbyteArray host, jint port, jlong timeout, jboolean no_delay,
        jboolean keepalive, jint idle, jint interval, jint retries, jint receive, jint send, jint capacity, jint overflow,
        jbyteArray name, jlong index, jbyteArray local_ip, jlong handle,
        jbyteArray ssid, jboolean prefix, jbyteArray passphrase, jint security, jboolean persistent, jlong wifi_timeout, jlong control, jboolean interactive, jint operation) {
    return tcp_endpoint_operation(env, type, host, port, timeout, no_delay, keepalive, idle, interval, retries, receive, send, capacity, overflow,
            name, index, local_ip, handle,
            ssid, prefix, passphrase, security, persistent, wifi_timeout, control, interactive, operation);
}
jlong NET(openTcp)(JNIEnv *env, jclass type, jbyteArray host, jint port, jlong timeout, jboolean no_delay,
        jboolean keepalive, jint idle, jint interval, jint retries, jint receive, jint send, jint capacity, jint overflow,
        jbyteArray name, jlong index, jbyteArray local_ip, jlong handle) {
    return Java_io_allblue_jni_NetNative_openTcpWifi(env, type, host, port, timeout, no_delay, keepalive, idle, interval, retries, receive, send, capacity, overflow, name, index, local_ip, handle,
            NULL, JNI_FALSE, NULL, 0, JNI_FALSE, 0, 0, JNI_FALSE);
}

jlong NET(openTcpControlled)(JNIEnv *env, jclass type, jbyteArray host, jint port, jlong timeout, jboolean no_delay,
        jboolean keepalive, jint idle, jint interval, jint retries, jint receive, jint send, jint capacity, jint overflow,
        jbyteArray name, jlong index, jbyteArray local_ip, jlong handle, jlong control, jboolean interactive) {
    return Java_io_allblue_jni_NetNative_openTcpWifi(env, type, host, port, timeout, no_delay, keepalive, idle, interval, retries, receive, send, capacity, overflow, name, index, local_ip, handle,
            NULL, JNI_FALSE, NULL, 0, JNI_FALSE, 0, control, interactive);
}

static jlong udp_endpoint_operation(JNIEnv *env, jclass type, jbyteArray host, jint port, jint local_port, jboolean broadcast,
        jbyteArray group, jint max_datagram, jbyteArray name, jlong index, jbyteArray local_ip, jlong handle,
        jbyteArray ssid, jboolean prefix, jbyteArray passphrase, jint security, jboolean persistent, jlong wifi_timeout, jlong control, jboolean interactive, jint operation) {
    if (operation == 0) { REQUIRE_NET(env, open_udp, 0); }
    net_args args = {env, NULL};
    allblue_network_binding_t binding;
    allblue_udp_endpoint_t o = {0};
    o.struct_size = sizeof(o);
    o.remote_host = net_bytes(&args, host, 1, NULL);
    o.remote_port = (uint16_t)port;
    o.local_port = (uint16_t)local_port;
    o.broadcast = broadcast;
    o.multicast_group = net_bytes(&args, group, 1, NULL);
    o.max_datagram_size = (uint16_t)max_datagram;
    o.bind = net_bind(&args, &binding, name, index, local_ip, handle);
    allblue_wifi_config_t wifi = {0};
    o.wifi = wifi_options(&args, &wifi, ssid, prefix, passphrase, security, persistent, wifi_timeout);
    jlong result = 0;
    if (!(*env)->ExceptionCheck(env)) {
        channel *ch = operation ? NULL : allocate(env, sizeof(*ch));
        if (operation || ch) result = endpoint_operation(env, 6, &o, control, interactive, operation, ch);
        if (!result) free(ch);
    }
    net_done(&args);
    return result;
}


jlong NET(openUdpWifi)(JNIEnv *env, jclass type, jbyteArray host, jint port, jint local_port, jboolean broadcast,
        jbyteArray group, jint max_datagram, jbyteArray name, jlong index, jbyteArray local_ip, jlong handle,
        jbyteArray ssid, jboolean prefix, jbyteArray passphrase, jint security, jboolean persistent, jlong wifi_timeout, jlong control, jboolean interactive) {
    return udp_endpoint_operation(env, type, host, port, local_port, broadcast, group, max_datagram,
            name, index, local_ip, handle,
            ssid, prefix, passphrase, security, persistent, wifi_timeout, control, interactive, 0);
}

jlong NET(udpEndpointOperation)(JNIEnv *env, jclass type, jbyteArray host, jint port, jint local_port, jboolean broadcast,
        jbyteArray group, jint max_datagram, jbyteArray name, jlong index, jbyteArray local_ip, jlong handle,
        jbyteArray ssid, jboolean prefix, jbyteArray passphrase, jint security, jboolean persistent, jlong wifi_timeout, jlong control, jboolean interactive, jint operation) {
    return udp_endpoint_operation(env, type, host, port, local_port, broadcast, group, max_datagram,
            name, index, local_ip, handle,
            ssid, prefix, passphrase, security, persistent, wifi_timeout, control, interactive, operation);
}
jlong NET(openUdp)(JNIEnv *env, jclass type, jbyteArray host, jint port, jint local_port, jboolean broadcast,
        jbyteArray group, jint max_datagram, jbyteArray name, jlong index, jbyteArray local_ip, jlong handle) {
    return Java_io_allblue_jni_NetNative_openUdpWifi(env, type, host, port, local_port, broadcast, group, max_datagram, name, index, local_ip, handle,
            NULL, JNI_FALSE, NULL, 0, JNI_FALSE, 0, 0, JNI_FALSE);
}

jlong NET(openUdpControlled)(JNIEnv *env, jclass type, jbyteArray host, jint port, jint local_port, jboolean broadcast,
        jbyteArray group, jint max_datagram, jbyteArray name, jlong index, jbyteArray local_ip, jlong handle, jlong control, jboolean interactive) {
    return Java_io_allblue_jni_NetNative_openUdpWifi(env, type, host, port, local_port, broadcast, group, max_datagram, name, index, local_ip, handle,
            NULL, JNI_FALSE, NULL, 0, JNI_FALSE, 0, control, interactive);
}
