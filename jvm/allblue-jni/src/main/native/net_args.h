#ifndef ALLBLUE_NET_ARGS_H
#define ALLBLUE_NET_ARGS_H
#include "bridge.h"

enum { NET_WIFI_SECURITY_UNSUPPORTED = 3 };

#define NET(name) JNIEXPORT JNICALL Java_io_allblue_jni_NetNative_##name
#define REQUIRE_NET(env, name, failure) do { \
    if (!core.name) { raise_java(env, "java/lang/UnsupportedOperationException", \
            "Native library does not support " #name); return failure; } \
} while (0)

typedef struct net_block net_block;
typedef struct { JNIEnv *env; net_block *first; } net_args;
void *net_alloc(net_args *args, size_t count, size_t width);
char *net_bytes(net_args *args, jbyteArray input, int string, size_t *length);
void net_done(net_args *args);
const allblue_network_binding_t *net_bind(net_args *args, allblue_network_binding_t *bind,
        jbyteArray name, jlong index, jbyteArray local_ip, jlong handle);

extern jmethodID net_receive, net_complete;
void net_deliver(JNIEnv *env, jobject listener, const allblue_net_detail_t *detail);
void net_found(const allblue_net_detail_t *detail, void *ctx);
void net_finished(int32_t status, const char *diagnostic, void *ctx);
void net_info(const allblue_wifi_info_t *info, void *ctx);
void net_point(const allblue_wifi_access_point_t *point, void *ctx);
typedef struct { JNIEnv *env; jobject listener; } net_sync;
#endif
