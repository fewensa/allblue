#ifndef ALLBLUE_JNI_CUSTOM_DRIVER_H
#define ALLBLUE_JNI_CUSTOM_DRIVER_H
#include "bridge.h"

typedef struct {
    jobject adapter;
    jmethodID attach, detach, size, ready, write, close;
    jmethodID profile, read_gatt, limits;
} driver;

allblue_custom_gatt_t custom_gatt_callbacks(jboolean observes_mtu);
#endif
