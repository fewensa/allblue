#include "net_args.h"

// Record allocations independently so every partially constructed call has one cleanup path.
struct net_block { void *value; net_block *next; };

void *net_alloc(net_args *args, size_t count, size_t width) {
    if ((*args->env)->ExceptionCheck(args->env) || !count) return NULL;
    if (count > SIZE_MAX / width) {
        raise_java(args->env, "java/lang/IllegalArgumentException", "Network options are too large");
        return NULL;
    }
    net_block *block = allocate(args->env, sizeof(*block));
    if (!block) return NULL;
    block->next = args->first;
    args->first = block;
    block->value = allocate(args->env, count * width);
    return block->value;
}

char *net_bytes(net_args *args, jbyteArray input, int string, size_t *length) {
    JNIEnv *env = args->env;
    if (!input || (*env)->ExceptionCheck(env)) return NULL;
    jsize n = (*env)->GetArrayLength(env, input);
    char *result = net_alloc(args, (size_t)n + 1, 1);
    if (!result) return NULL;
    if (n) (*env)->GetByteArrayRegion(env, input, 0, n, (jbyte *)result);
    if (string && memchr(result, 0, (size_t)n))
        raise_java(env, "java/lang/IllegalArgumentException", "Embedded NUL in network string");
    if (length) *length = (size_t)n;
    return result;
}

void net_done(net_args *args) {
    while (args->first) {
        net_block *block = args->first;
        args->first = block->next;
        free(block->value);
        free(block);
    }
}
const allblue_network_binding_t *net_bind(net_args *args, allblue_network_binding_t *bind,
        jbyteArray name, jlong index, jbyteArray local_ip, jlong handle) {
    if (!name && !index && !local_ip && !handle) return NULL;
    bind->interface_name = net_bytes(args, name, 1, NULL);
    bind->interface_index = (uint32_t)index;
    bind->local_ip = net_bytes(args, local_ip, 1, NULL);
    bind->network_handle = (uint64_t)handle;
    return bind;
}
