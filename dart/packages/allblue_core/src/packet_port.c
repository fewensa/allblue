#include <dart_native_api.h>
#include <stddef.h>

typedef struct {
    Dart_Port port;
    bool (*post)(Dart_Port, Dart_CObject *);
} packet_port;

typedef struct {
    const uint8_t *data;
    size_t length;
    uint8_t kind;
    const char *service_uuid, *characteristic_uuid, *remote_ip;
    uint16_t remote_port;
    const char *source;
} packet_detail;

static Dart_CObject integer(int64_t value) {
    Dart_CObject obj = {0};
    obj.type = Dart_CObject_kInt64;
    obj.value.as_int64 = value;
    return obj;
}

static Dart_CObject uuid(const char *value) {
    Dart_CObject obj = {0};
    if (value) {
        obj.type = Dart_CObject_kString;
        obj.value.as_string = value;
    }
    return obj;
}

// PostCObject copies typed data and strings before returning to the native producer.
#ifdef _WIN32
__declspec(dllexport)
#else
__attribute__((visibility("default"), used))
#endif
void allblue_dart_post_packet(const packet_detail *p, void *context) {
    packet_port *target = context;
    Dart_CObject bytes = {0}, message = {0};
    Dart_CObject sid = uuid(p->service_uuid), cid = uuid(p->characteristic_uuid);
    Dart_CObject kind = integer(p->kind), remote = uuid(p->remote_ip);
    Dart_CObject port = integer(p->remote_port), source = uuid(p->source);
    Dart_CObject *fields[] = {&bytes, &sid, &cid, &kind, &remote, &port, &source};
    bytes.type = Dart_CObject_kTypedData;
    bytes.value.as_typed_data.type = Dart_TypedData_kUint8;
    bytes.value.as_typed_data.length = (intptr_t)p->length;
    bytes.value.as_typed_data.values = (uint8_t *)p->data;
    message.type = Dart_CObject_kArray;
    message.value.as_array.length = 7;
    message.value.as_array.values = fields;
    if (!target->post(target->port, &message)) return;
}

typedef struct {
    packet_port target;
    uint8_t fired;
} submission_port;

// The caller keeps this context alive until the synchronous native write returns.
#ifdef _WIN32
__declspec(dllexport)
#else
__attribute__((visibility("default"), used))
#endif
void allblue_dart_post_submitted(void *context) {
    submission_port *submission = context;
    Dart_CObject event = integer(1);
    submission->fired = submission->target.post(submission->target.port, &event);
}
