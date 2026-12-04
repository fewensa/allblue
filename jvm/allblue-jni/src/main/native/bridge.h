#ifndef ALLBLUE_JNI_BRIDGE_H
#define ALLBLUE_JNI_BRIDGE_H

#include <jni.h>
#include <limits.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include "core_abi.h"
#include "hid_abi.h"

#define CORE(name) JNIEXPORT JNICALL Java_io_allblue_jni_CoreNative_##name
#define HID(name) JNIEXPORT JNICALL Java_io_allblue_jni_HidNative_##name
#define HANDLE(type, value) ((type *)(intptr_t)(value))
#define TOKEN(value) ((jlong)(intptr_t)(value))

typedef struct {
    jobject events;
    uint64_t id;
    void *discoverer;
} subscription;

typedef struct {
    allblue_channel_t *handle;
    allblue_custom_sink_t *sink; /* Borrowed from the loopback driver. */
    subscription *parser;
} channel;

extern jmethodID advertisement_method, manufacturer_method, service_data_method;
void copy_advertisement(JNIEnv *env, const allblue_device_t *device, jobject record);
typedef struct {
    JNIEnv *env;
    int attached;
} callback_thread;

int enter_callback_thread(callback_thread *thread);
void leave_callback_thread(callback_thread *thread);
extern JavaVM *vm;
extern jclass record_class, bytes_class;
extern jmethodID record_ctor, packet_method, detail_method, complete_method, received_packet_method, state_method, device_method, flow_method;
allblue_status_t open_endpoint(JNIEnv *env, int32_t kind, const void *options, jlong control,
        jboolean interactive, allblue_channel_t **out);
jlong endpoint_operation(JNIEnv *env, int32_t kind, const void *options, jlong control,
        jboolean interactive, jint operation, channel *ch);
jlong pair_classic(JNIEnv *env, const allblue_classic_open_opts_t *options, jlong dialog);
void raise_java(JNIEnv *env, const char *type, const char *message);
void *allocate(JNIEnv *env, size_t count);
void throw_status(JNIEnv *env, int status, const char *message);
int check(JNIEnv *env, int status, int is_hid);
jbyteArray bytes(JNIEnv *env, const void *data, size_t length);
char *copy_array(JNIEnv *env, jbyteArray array, int string);
subscription *subscribe(JNIEnv *env, jobject events);
void release(JNIEnv *env, subscription *sub);
void on_data(const uint8_t *data, size_t size, void *ctx);
void on_packet(const uint8_t *data, size_t size, const char *service, const char *characteristic, void *ctx);
void on_complete(void *ctx);
void on_detail(const allblue_packet_detail_t *detail, void *ctx);
void on_state(int32_t state, void *ctx);
void on_report(uint8_t id, const uint8_t *data, size_t size, void *ctx);
void on_flow(const uint8_t *data, size_t size, int32_t *credits, int32_t *mtu, void *ctx);
void on_device(const allblue_device_t *device, void *ctx);
void on_hid_device(const allblue_hid_info_t *device, void *ctx);
jobject core_record(JNIEnv *env, const allblue_device_t *device);
jobject hid_record(JNIEnv *env, const allblue_hid_info_t *device);

#endif
