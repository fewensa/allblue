#include <dart_native_api.h>
#include <stdlib.h>

// ABI v1 callback layout from allblue.h. This shim ships inside the Dart package.
typedef struct {
    const char *interface_name;
    uint32_t interface_index;
    const char *local_ip;
    uint64_t network_handle;
} network_binding;
typedef struct { const char *key; const uint8_t *value; size_t length; } txt_record;
typedef struct {
    const char *host;
    uint16_t port;
    int32_t protocol;
    network_binding bind;
    const char *hostname, *service_type;
    const txt_record *txt;
    size_t txt_count;
    const uint8_t *response;
    size_t response_len;
} net_detail;
typedef struct {
    Dart_Port port;
    bool (*post)(Dart_Port, Dart_CObject *);
} net_port;

static Dart_CObject text(const char *s) {
    Dart_CObject o = {0};
    if (s) { o.type = Dart_CObject_kString; o.value.as_string = s; }
    return o;
}
static Dart_CObject integer(int64_t n) {
    Dart_CObject o = {0};
    o.type = Dart_CObject_kInt64;
    o.value.as_int64 = n;
    return o;
}
static Dart_CObject bytes(const uint8_t *p, size_t n) {
    Dart_CObject o = {0};
    o.type = Dart_CObject_kTypedData;
    o.value.as_typed_data.type = Dart_TypedData_kUint8;
    o.value.as_typed_data.length = (intptr_t)n;
    o.value.as_typed_data.values = (uint8_t *)p;
    return o;
}

#ifdef _WIN32
__declspec(dllexport)
#else
__attribute__((visibility("default"), used))
#endif
void allblue_dart_post_net(const net_detail *d, void *ctx) {
    net_port *target = ctx;
    // PostCObject snapshots every borrowed string and byte buffer before returning.
    const size_t fixed = 10;
    if (d->txt_count > (SIZE_MAX - fixed) / 2) return;
    size_t n = fixed + d->txt_count * 2;
    Dart_CObject *values = calloc(n, sizeof(*values));
    Dart_CObject **fields = calloc(n, sizeof(*fields));
    if (values && fields) {
        values[0] = text(d->host);
        values[1] = integer(d->port);
        values[2] = integer(d->protocol);
        values[3] = text(d->bind.interface_name);
        values[4] = integer(d->bind.interface_index);
        values[5] = text(d->bind.local_ip);
        values[6] = integer((int64_t)d->bind.network_handle);
        values[7] = text(d->hostname);
        values[8] = text(d->service_type);
        values[9] = bytes(d->response, d->response_len);
        for (size_t i = 0; i < d->txt_count; i++) {
            values[fixed+2*i] = text(d->txt[i].key);
            values[fixed+2*i+1] = bytes(d->txt[i].value, d->txt[i].length);
        }
        for (size_t i = 0; i < n; i++) fields[i] = &values[i];
        Dart_CObject message = {0};
        message.type = Dart_CObject_kArray;
        message.value.as_array.length = (intptr_t)n;
        message.value.as_array.values = fields;
        target->post(target->port, &message);
    }
    free(fields);
    free(values);
}
