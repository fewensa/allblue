#include "bridge.h"

void copy_advertisement(JNIEnv *env, const allblue_device_t *device, jobject record) {
    // All pointers returned by these accessors are borrowed from the current discovery record.
    if (!core.device_ble_advertisement || !core.device_ble_manufacturer_record || !core.device_ble_service_data)
        return;
    allblue_ble_advertisement_t ad;
    if (!check(env, core.device_ble_advertisement(device, &ad), 0)) return;
    const char *name = ad.metadata.local_name;
    jbyteArray local_name = name ? bytes(env, name, strlen(name)) : NULL;
    if ((*env)->ExceptionCheck(env)) return;
    jbyteArray address = ad.address ? bytes(env, ad.address, strlen(ad.address)) : NULL;
    if (!(*env)->ExceptionCheck(env))
        (*env)->CallVoidMethod(env, record, advertisement_method, local_name, address,
                ad.metadata.has_tx_power_level ? (jint)ad.metadata.tx_power_level : INT32_MIN);
    (*env)->DeleteLocalRef(env, local_name);
    (*env)->DeleteLocalRef(env, address);
    if ((*env)->ExceptionCheck(env)) return;

    for (size_t i = 0; i < ad.manufacturer_record_count; ++i) {
        allblue_ble_manufacturer_record_t frame;
        if (!check(env, core.device_ble_manufacturer_record(device, i, &frame), 0)) return;
        jbyteArray data = bytes(env, frame.data, frame.data_len);
        if (!(*env)->ExceptionCheck(env))
            (*env)->CallVoidMethod(env, record, manufacturer_method, (jint)frame.company_id, data);
        (*env)->DeleteLocalRef(env, data);
        if ((*env)->ExceptionCheck(env)) return;
    }
    for (size_t i = 0; i < ad.metadata.service_data_count; ++i) {
        allblue_ble_service_data_t service;
        if (!check(env, core.device_ble_service_data(device, i, &service), 0)) return;
        jbyteArray uuid = bytes(env, service.uuid, service.uuid_len);
        if ((*env)->ExceptionCheck(env)) return;
        jbyteArray data = bytes(env, service.data, service.data_len);
        if (!(*env)->ExceptionCheck(env))
            (*env)->CallVoidMethod(env, record, service_data_method, uuid, data);
        (*env)->DeleteLocalRef(env, uuid);
        (*env)->DeleteLocalRef(env, data);
        if ((*env)->ExceptionCheck(env)) return;
    }
}
