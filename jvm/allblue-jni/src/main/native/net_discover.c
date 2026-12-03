#include "net_args.h"

static char *element(net_args *args, jobjectArray array, jsize i, int text, size_t *len) {
    JNIEnv *env = args->env;
    if ((*env)->ExceptionCheck(env)) return NULL;
    jbyteArray item = (*env)->GetObjectArrayElement(env, array, i);
    char *value = net_bytes(args, item, text, len);
    (*env)->DeleteLocalRef(env, item);
    return value;
}

jlong NET(discover)(JNIEnv *env, jclass type, jbyteArray name, jlong index, jbyteArray local_ip, jlong handle,
        jobjectArray hosts, jobjectArray payloads, jintArray fields, jobjectArray services,
        jobjectArray candidates, jintArray ports, jbyteArray destination, jboolean deduplicate, jobject listener) {
    REQUIRE_NET(env, discover_net, 0);
    if (!hosts || !payloads || !fields || !services || !candidates || !ports) {
        raise_java(env, "java/lang/NullPointerException", "Missing discovery arrays");
        return 0;
    }
    jsize np = (*env)->GetArrayLength(env, hosts), nc = (*env)->GetArrayLength(env, candidates);
    jsize ns = (*env)->GetArrayLength(env, services);
    if (np > INT_MAX / 4 || (*env)->GetArrayLength(env, fields) != 4 * np ||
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
    o.mdns_destination = net_bytes(&args, destination, 1, NULL);
    allblue_udp_probe_t *p = net_alloc(&args, (size_t)np, sizeof(*p));
    for (jsize i = 0; i < np && !(*env)->ExceptionCheck(env); ++i) {
        jint v[4];
        (*env)->GetIntArrayRegion(env, fields, 4*i, 4, v);
        p[i].target = v[0];
        p[i].port = (uint16_t)v[1];
        p[i].response_port = (uint16_t)v[2];
        p[i].interval_ms = (uint32_t)v[3];
        p[i].host = element(&args, hosts, i, 1, NULL);
        p[i].payload = (uint8_t *)element(&args, payloads, i, 0, &p[i].payload_len);
    }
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
        if (check(env, core.discover_net(&o, net_found, sub, &scan), 0)) sub->discoverer = scan;
        else { release(env, sub); sub = NULL; }
    }
    net_done(&args);
    return TOKEN(sub);
}
