#include <dart_native_api.h>
#include <stddef.h>

void *calloc(size_t count, size_t size);
void free(void *pointer);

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
    const char *(*instance_name)(const net_detail *);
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
    const size_t fixed = 11;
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
        values[10] = text(target->instance_name(d));
        for (size_t i = 0; i < d->txt_count; i++) {
            values[fixed+2*i] = text(d->txt[i].key);
            values[fixed+2*i+1] = bytes(d->txt[i].value, d->txt[i].length);
        }
        for (size_t i = 0; i < n; i++) fields[i] = &values[i];
        Dart_CObject message = {0};
        message.type = Dart_CObject_kArray;
        message.value.as_array.length = (intptr_t)n;
        message.value.as_array.values = fields;
        if (!target->post(target->port, &message)) goto release;
    }
release:
    free(fields);
    free(values);
}

#ifdef _WIN32
__declspec(dllexport)
#else
__attribute__((visibility("default"), used))
#endif
void allblue_dart_complete_net(int32_t status, const char *diagnostic, void *ctx) {
    net_port *target = ctx;
    Dart_CObject code = integer(status), message = text(diagnostic);
    Dart_CObject *values[] = {&code, &message};
    Dart_CObject result = {.type = Dart_CObject_kArray};
    result.value.as_array.length = 2;
    result.value.as_array.values = values;
    if (!target->post(target->port, &result)) return;
}

typedef struct allblue_device_t {
  uint32_t struct_size;
  const char *id;
  const char *name;
  int32_t transport;
  int16_t rssi;
  uint8_t connectable;
  uint8_t paired;
  uint16_t vid;
  uint16_t pid;
  int32_t interface_number;
  const char *serial_number;
  const char *path;
  const uint8_t *manufacturer_data;
  size_t manufacturer_data_len;
  uint16_t manufacturer_company_id;
  const char *const *service_uuids;
  size_t service_uuids_len;
} allblue_device_t;

#ifdef _WIN32
__declspec(dllexport)
#else
__attribute__((visibility("default"), used))
#endif
void allblue_dart_post_classic(const allblue_device_t *d, void *ctx) {
    net_port *target = ctx;
    if (d->service_uuids_len > SIZE_MAX - 4) return;
    size_t n = d->service_uuids_len + 4;
    Dart_CObject *values = calloc(n, sizeof(*values));
    Dart_CObject **fields = calloc(n, sizeof(*fields));
    if (values && fields) {
        values[0] = text(d->id);
        values[1] = text(d->name);
        values[2] = integer(d->paired);
        values[3] = integer(d->rssi);
        for (size_t i = 4; i < n; i++) values[i] = text(d->service_uuids[i - 4]);
        for (size_t i = 0; i < n; i++) fields[i] = &values[i];
        Dart_CObject msg = {.type = Dart_CObject_kArray};
        msg.value.as_array.length = (intptr_t)n;
        msg.value.as_array.values = fields;
        if (!target->post(target->port, &msg)) goto release;
    }
release:
    free(fields);
    free(values);
}
#ifdef _WIN32
__declspec(dllexport)
#else
__attribute__((visibility("default"), used))
#endif
void allblue_dart_complete_classic(void *ctx) {
    net_port *target = ctx;
    Dart_CObject msg = {.type = Dart_CObject_kNull};
    if (!target->post(target->port, &msg)) return;
}
