#include "net_args.h"

static char *element(net_args *args, jobjectArray array, jsize i, int text, size_t *len) {
    JNIEnv *env = args->env;
    if ((*env)->ExceptionCheck(env)) return NULL;
    jbyteArray item = (*env)->GetObjectArrayElement(env, array, i);
    char *value = net_bytes(args, item, text, len);
    (*env)->DeleteLocalRef(env, item);
    return value;
}

static jlong discover(JNIEnv *env, jbyteArray name, jlong index, jbyteArray local_ip, jlong handle,
        jobjectArray hosts, jobjectArray payloads, jintArray fields, jobjectArray services,
        jobjectArray candidates, jintArray ports, jbyteArray destination, jboolean deduplicate,
        jsize stride, jboolean stop_udp, jboolean defer_match, int access, jobject listener) {
    REQUIRE_NET(env, discover_net, 0);
    if (access > 0 && !core.discover_net_with_access) {
        throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "Configured network access is unavailable");
        return 0;
    }
    if (!hosts || !payloads || !fields || !services || !candidates || !ports) {
        raise_java(env, "java/lang/NullPointerException", "Missing discovery arrays");
        return 0;
    }
    jsize np = (*env)->GetArrayLength(env, hosts), nc = (*env)->GetArrayLength(env, candidates);
    jsize ns = (*env)->GetArrayLength(env, services);
    if (np > INT_MAX / stride || (*env)->GetArrayLength(env, fields) != stride * np ||
        (*env)->GetArrayLength(env, payloads) != np || (*env)->GetArrayLength(env, ports) != nc) {
        raise_java(env, "java/lang/IllegalArgumentException", "Mismatched discovery arrays");
        return 0;
    }
    net_args args = {env, NULL};
    allblue_network_binding_t binding;
    allblue_net_discovery_options_t o = {0};
    o.struct_size = sizeof(o);
    o.bind = net_bind(&args, &binding, name, index, local_ip, handle);
    o.repeat_responses = !deduplicate;
    o.stop_udp_on_first_match = stop_udp;
    o.defer_udp_match = defer_match;
    o.on_finished = net_finished;
    o.mdns_destination = net_bytes(&args, destination, 1, NULL);
    allblue_udp_probe_t *p = net_alloc(&args, (size_t)np, sizeof(*p));
    allblue_udp_schedule_t *schedule = stride == 6 ? net_alloc(&args, (size_t)np, sizeof(*schedule)) : NULL;
    int needs_schedule = stop_udp;
    for (jsize i = 0; i < np && !(*env)->ExceptionCheck(env); ++i) {
        jint v[6];
        (*env)->GetIntArrayRegion(env, fields, stride*i, stride, v);
        if ((*env)->ExceptionCheck(env)) break;
        p[i].target = v[0];
        p[i].port = (uint16_t)v[1];
        p[i].response_port = (uint16_t)v[2];
        p[i].interval_ms = (uint32_t)v[3];
        p[i].host = element(&args, hosts, i, 1, NULL);
        p[i].payload = (uint8_t *)element(&args, payloads, i, 0, &p[i].payload_len);
        if (schedule) {
            schedule[i].start_after_ms = (uint32_t)v[4];
            schedule[i].max_hosts = (uint16_t)v[5];
            needs_schedule |= v[0] >= 4 || v[4] != 0;
        }
    }
    if (needs_schedule && !core.net_accept_udp) {
        if (!(*env)->ExceptionCheck(env)) throw_status(env, ALLBLUE_ERR_UNSUPPORTED, "UDP probe scheduling is unavailable");
        net_done(&args);
        return 0;
    }
    o.udp_schedules = schedule;
    o.udp_probes = p;
    o.udp_probe_count = (size_t)np;
    allblue_net_candidate_t *c = net_alloc(&args, (size_t)nc, sizeof(*c));
    for (jsize i = 0; i < nc && !(*env)->ExceptionCheck(env); ++i) {
        jint port;
        (*env)->GetIntArrayRegion(env, ports, i, 1, &port);
        c[i].port = (uint16_t)port;
        c[i].host = element(&args, candidates, i, 1, NULL);
    }
    o.tcp_candidates = c;
    o.tcp_candidate_count = (size_t)nc;
    const char **s = net_alloc(&args, (size_t)ns, sizeof(*s));
    for (jsize i = 0; i < ns && !(*env)->ExceptionCheck(env); ++i) s[i] = element(&args, services, i, 1, NULL);
    o.mdns_service_types = s;
    o.mdns_service_count = (size_t)ns;
    subscription *sub = NULL;
    if (!(*env)->ExceptionCheck(env)) sub = subscribe(env, listener);
    if (sub) {
        allblue_discoverer_t *scan = NULL;
        int status = access >= 0 && core.discover_net_with_access
            ? core.discover_net_with_access(&o, (uint8_t)access, NULL, net_found, sub, &scan)
            : core.discover_net(&o, net_found, sub, &scan);
        if (check(env, status, 0)) sub->discoverer = scan;
        else { release(env, sub); sub = NULL; }
    }
    net_done(&args);
    return TOKEN(sub);
}

jlong NET(discover)(JNIEnv *env, jclass type, jbyteArray name, jlong index, jbyteArray local_ip, jlong handle,
        jobjectArray hosts, jobjectArray payloads, jintArray fields, jobjectArray services,
        jobjectArray candidates, jintArray ports, jbyteArray destination, jboolean deduplicate, jobject listener) {
    return discover(env, name, index, local_ip, handle, hosts, payloads, fields, services, candidates, ports,
            destination, deduplicate, 4, 0, 0, -1, listener);
}

jlong NET(discoverScheduled)(JNIEnv *env, jclass type, jbyteArray name, jlong index, jbyteArray local_ip, jlong handle,
        jobjectArray hosts, jobjectArray payloads, jintArray fields, jobjectArray services,
        jobjectArray candidates, jintArray ports, jbyteArray destination, jboolean deduplicate,
        jboolean stop_udp, jboolean defer_match, jobject listener) {
    return discover(env, name, index, local_ip, handle, hosts, payloads, fields, services, candidates, ports,
            destination, deduplicate, 6, stop_udp, defer_match, -1, listener);
}

jlong NET(discoverWithAccess)(JNIEnv *env, jclass type, jbyteArray name, jlong index, jbyteArray local_ip, jlong handle,
        jobjectArray hosts, jobjectArray payloads, jintArray fields, jobjectArray services,
        jobjectArray candidates, jintArray ports, jbyteArray destination, jboolean deduplicate,
        jboolean stop_udp, jboolean defer_match, jboolean interactive, jobject listener) {
    return discover(env, name, index, local_ip, handle, hosts, payloads, fields, services, candidates, ports,
            destination, deduplicate, 6, stop_udp, defer_match, interactive, listener);
}

void NET(acceptUdp)(JNIEnv *env, jclass type, jlong token) {
    REQUIRE_NET(env, net_accept_udp, );
    subscription *sub = HANDLE(subscription, token);
    check(env, core.net_accept_udp(sub->discoverer), 0);
}
