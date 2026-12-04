#include "net_args.h"

static jlong openTcp_impl(JNIEnv *env, jclass type, jbyteArray host, jint port, jlong timeout, jboolean no_delay,
        jboolean keepalive, jint idle, jint interval, jint retries, jint receive, jint send, jint capacity, jint overflow,
        jbyteArray name, jlong index, jbyteArray local_ip, jlong handle, jlong control, jboolean interactive) {
    REQUIRE_NET(env, open_tcp, 0);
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
    channel *ch = NULL;
    if (!(*env)->ExceptionCheck(env)) ch = allocate(env, sizeof(*ch));
    if (ch && !check(env, open_endpoint(env, 5, &o, control, interactive, &ch->handle), 0)) { free(ch); ch = NULL; }
    net_done(&args);
    return TOKEN(ch);
}

jlong NET(openTcp)(JNIEnv *env, jclass type, jbyteArray host, jint port, jlong timeout, jboolean no_delay,
        jboolean keepalive, jint idle, jint interval, jint retries, jint receive, jint send, jint capacity, jint overflow,
        jbyteArray name, jlong index, jbyteArray local_ip, jlong handle) {
    return openTcp_impl(env, type, host, port, timeout, no_delay, keepalive, idle, interval, retries, receive, send, capacity, overflow, name, index, local_ip, handle, 0, JNI_FALSE);
}

jlong NET(openTcpControlled)(JNIEnv *env, jclass type, jbyteArray host, jint port, jlong timeout, jboolean no_delay,
        jboolean keepalive, jint idle, jint interval, jint retries, jint receive, jint send, jint capacity, jint overflow,
        jbyteArray name, jlong index, jbyteArray local_ip, jlong handle, jlong control, jboolean interactive) {
    return openTcp_impl(env, type, host, port, timeout, no_delay, keepalive, idle, interval, retries, receive, send, capacity, overflow, name, index, local_ip, handle, control, interactive);
}

static jlong openUdp_impl(JNIEnv *env, jclass type, jbyteArray host, jint port, jint local_port, jboolean broadcast,
        jbyteArray group, jint max_datagram, jbyteArray name, jlong index, jbyteArray local_ip, jlong handle, jlong control, jboolean interactive) {
    REQUIRE_NET(env, open_udp, 0);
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
    channel *ch = NULL;
    if (!(*env)->ExceptionCheck(env)) ch = allocate(env, sizeof(*ch));
    if (ch && !check(env, open_endpoint(env, 6, &o, control, interactive, &ch->handle), 0)) { free(ch); ch = NULL; }
    net_done(&args);
    return TOKEN(ch);
}

jlong NET(openUdp)(JNIEnv *env, jclass type, jbyteArray host, jint port, jint local_port, jboolean broadcast,
        jbyteArray group, jint max_datagram, jbyteArray name, jlong index, jbyteArray local_ip, jlong handle) {
    return openUdp_impl(env, type, host, port, local_port, broadcast, group, max_datagram, name, index, local_ip, handle, 0, JNI_FALSE);
}

jlong NET(openUdpControlled)(JNIEnv *env, jclass type, jbyteArray host, jint port, jint local_port, jboolean broadcast,
        jbyteArray group, jint max_datagram, jbyteArray name, jlong index, jbyteArray local_ip, jlong handle, jlong control, jboolean interactive) {
    return openUdp_impl(env, type, host, port, local_port, broadcast, group, max_datagram, name, index, local_ip, handle, control, interactive);
}
