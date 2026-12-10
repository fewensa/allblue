#ifndef ALLBLUE_DART_NATIVE_API_H
#define ALLBLUE_DART_NATIVE_API_H

#include <stdbool.h>
#include <stdint.h>

/* Subset of Dart's versioned native port ABI. Keep the union size and alignment
 * of Dart_CObject from runtime/include/dart_native_api.h. The VM's post callback
 * is supplied by the caller so this shim requires no Dart library at link time. */
typedef int64_t Dart_Port;
typedef enum {
    Dart_CObject_kNull = 0,
    Dart_CObject_kInt64 = 3,
    Dart_CObject_kString = 5,
    Dart_CObject_kArray = 6,
    Dart_CObject_kTypedData = 7,
} Dart_CObject_Type;
typedef enum {
    Dart_TypedData_kUint8 = 2,
} Dart_TypedData_Type;

typedef struct _Dart_CObject {
    Dart_CObject_Type type;
    union {
        int64_t as_int64;
        const char *as_string;
        struct {
            intptr_t length;
            struct _Dart_CObject **values;
        } as_array;
        struct {
            Dart_TypedData_Type type;
            intptr_t length;
            const uint8_t *values;
        } as_typed_data;
        struct {
            Dart_TypedData_Type type;
            intptr_t length;
            uint8_t *data;
            void *peer;
            void (*callback)(void *, void *);
        } abi_storage;
    } value;
} Dart_CObject;

#endif
