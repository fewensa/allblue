#include "net_args.h"

static allblue_custom_flow_t flow_config(subscription *s, jint credits, jint mtu) {
    allblue_custom_flow_t config = {sizeof(config), (uint32_t)credits, (uint32_t)mtu, on_flow, s};
    return config;
}

static jlong open_impl(JNIEnv *env, jclass type, jint transport, jobjectArray text, jintArray options,
                 jobject parser, jint credits, jint mtu, jlong control, jboolean interactive, jint operation, jlong dialog) {
    channel *ch = allocate(env, sizeof(*ch));
    if (!ch) return 0;
    jlong result = 0;
    char *s[5] = {0};
    jint n[13] = {0};
    n[9] = n[10] = -1;
    jsize count = options ? (*env)->GetArrayLength(env, options) : 0;
    if (!text || !options || (*env)->GetArrayLength(env, text) != 5 ||
        (count != 9 && !(transport == ALLBLUE_TRANSPORT_SERIAL && count == 10) &&
         !(transport == ALLBLUE_TRANSPORT_USB && (count == 12 || count == 13)))) {
        raise_java(env, "java/lang/IllegalArgumentException", "Invalid endpoint fields");
        goto done;
    }
    (*env)->GetIntArrayRegion(env, options, 0, count, n);
    if ((*env)->ExceptionCheck(env)) goto done;
    for (jsize i = 0; i < 5; i++) {
        jbyteArray item = (*env)->GetObjectArrayElement(env, text, i);
        if (item) s[i] = copy_array(env, item, 1);
        (*env)->DeleteLocalRef(env, item);
        if ((*env)->ExceptionCheck(env)) goto done;
    }
    if (parser && !(ch->parser = subscribe(env, parser))) goto done;
    allblue_custom_flow_t flow = flow_config(ch->parser, credits, mtu);
    switch (transport) {
        case ALLBLUE_TRANSPORT_BLE: {
            allblue_ble_open_opts_t opts = {
                .struct_size=sizeof(opts), .device_id=s[0], .service_uuid=s[1], .write_uuid=s[2],
                .notify_uuid=s[3], .flow_uuid=s[4], .service_selection_order=(size_t)n[4], .profile=n[0], .write_with_response=n[1],
                .write_mode=n[2], .override_chunk_size=(size_t)n[3], .custom_flow=parser ? &flow : NULL,
                .connect_timeout_ms=(uint32_t)n[7], .ring_capacity=(size_t)n[8]};
            result = endpoint_operation(env, 1, &opts, control, interactive, operation, ch);
            break;
        }
        case ALLBLUE_TRANSPORT_CLASSIC: {
            allblue_classic_open_opts_t opts = {
                .struct_size=sizeof(opts), .device_id=s[0], .spp_uuid=s[1], .mfi_protocol=s[2],
                .rfcomm_channel=(uint8_t)n[2], .overflow_policy=(size_t)n[1], .secure=(uint8_t)n[0], .connect_timeout_ms=(uint32_t)n[7], .ring_capacity=(size_t)n[8]};
            result = dialog ? pair_classic(env, &opts, dialog)
                : endpoint_operation(env, 2, &opts, control, interactive, operation, ch);
            break;
        }
        case ALLBLUE_TRANSPORT_USB: {
            allblue_usb_open_opts_t opts = {
                .struct_size=sizeof(opts), .vid=(uint16_t)n[0], .pid=(uint16_t)n[1], .serial_number=s[0],
                .interface_number=n[2], .in_endpoint=n[3], .out_endpoint=n[4], .backend=n[5],
                .device_id=s[1], .has_configuration_value=n[9] >= 0, .configuration_value=(uint8_t)n[9],
                .has_alternate_setting=n[10] >= 0, .alternate_setting=(uint8_t)n[10], .detach_kernel_driver=(int8_t)n[11],
                .zero_length_in_policy=(size_t)n[12], .android_fd=count == 13 ? n[6] : -1, .open_timeout_ms=(uint32_t)n[7], .ring_capacity=(size_t)n[8]};
            result = endpoint_operation(env, 3, &opts, control, interactive, operation, ch);
            break;
        }
        case ALLBLUE_TRANSPORT_SERIAL: {
            allblue_serial_open_opts_t opts = {
                .struct_size=sizeof(opts), .path=s[0], .baud_rate=(uint32_t)n[0], .data_bits=(uint8_t)n[1],
                .parity=(uint8_t)n[2], .stop_bits=(uint8_t)n[3], .flow_control=(uint8_t)n[4],
                .vid=(uint16_t)n[5], .pid=(uint16_t)n[6], .android_fd=n[9], .ring_capacity=(size_t)n[8]};
            result = endpoint_operation(env, 4, &opts, control, interactive, operation, ch);
            break;
        }
        default:
            raise_java(env, "java/lang/IllegalArgumentException", "Unknown transport");
            goto done;
    }
done:
    for (size_t i = 0; i < 5; i++) free(s[i]);
    if (!ch->handle) { release(env, ch->parser); free(ch); }
    return result;
}

jlong CORE(open)(JNIEnv *env, jclass type, jint transport, jobjectArray text, jintArray options,
                 jobject parser, jint credits, jint mtu) {
    return open_impl(env, type, transport, text, options, parser, credits, mtu, 0, JNI_FALSE, 0, 0);
}

jlong CORE(openControlled)(JNIEnv *env, jclass type, jint transport, jobjectArray text, jintArray options,
                 jobject parser, jint credits, jint mtu, jlong control, jboolean interactive) {
    return open_impl(env, type, transport, text, options, parser, credits, mtu, control, interactive, 0, 0);
}

jlong CORE(endpointAccess)(JNIEnv *env, jclass type, jint transport, jobjectArray text, jintArray options,
                 jlong control, jboolean interactive, jint operation) {
    return open_impl(env, type, transport, text, options, NULL, 0, 0, control, interactive, operation, 0);
}

jlong CORE(classicPairing)(JNIEnv *env, jclass type, jobjectArray text, jintArray options, jlong dialog) {
    return open_impl(env, type, ALLBLUE_TRANSPORT_CLASSIC, text, options, NULL, 0, 0,
            0, JNI_TRUE, ALLBLUE_ACCESS_PAIR, dialog);
}

jint CORE(transfer)(JNIEnv *env, jclass type, jlong token, jint op, jbyteArray array, jobject direct,
                    jint offset, jint length, jlong timeout, jint mode) {
    allblue_channel_t *ch = HANDLE(channel, token)->handle;
    uint8_t stack[4096], *buf = stack;
    jlong capacity = direct ? (*env)->GetDirectBufferCapacity(env, direct)
                            : array ? (*env)->GetArrayLength(env, array) : -1;
    if (offset < 0 || length < 0 || (jlong)offset + length > capacity || timeout < 0 ||
            timeout > UINT32_MAX || op < 0 || op > 3) {
        raise_java(env, "java/lang/IllegalArgumentException", "Invalid transfer range");
        return 0;
    }
    if (direct && length) {
        uint8_t *base = (*env)->GetDirectBufferAddress(env, direct);
        if (!base) {
            raise_java(env, "java/lang/IllegalArgumentException", "Unavailable direct buffer");
            return 0;
        }
        buf = base + offset;
    } else if (array && (size_t)length > sizeof(stack)) {
        buf = allocate(env, (size_t)length);
        if (!buf) return 0;
    }
    size_t count = (size_t)length;
    allblue_status_t status;
    switch (op) {
        case 0:
            if (array && length) (*env)->GetByteArrayRegion(env, array, offset, length, (jbyte *)buf);
            if ((*env)->ExceptionCheck(env)) goto done;
            status = core.channel_write(ch, buf, count, mode);
            break;
        case 1: status = core.channel_read(ch, buf, count, (uint32_t)timeout, &count); break;
        case 2: status = core.channel_read_exact(ch, buf, count, (uint32_t)timeout); break;
        default: status = core.channel_try_read(ch, buf, count, &count); break;
    }
    if (check(env, status, 0) && op && array && count)
        (*env)->SetByteArrayRegion(env, array, offset, (jsize)count, (jbyte *)buf);
done:
    if (array && buf != stack) free(buf);
    return (jint)count;
}

void CORE(writeCharacteristic)(JNIEnv *env, jclass type, jlong token, jbyteArray data,
                              jbyteArray uuid, jint response, jint mode) {
    REQUIRE_NET(env, ble_write_characteristic, );
    net_args args = {env, NULL};
    size_t length = 0;
    const uint8_t *payload = (const uint8_t *)net_bytes(&args, data, 0, &length);
    const char *id = net_bytes(&args, uuid, 1, NULL);
    if (!(*env)->ExceptionCheck(env))
        check(env, core.ble_write_characteristic(HANDLE(channel, token)->handle, id, response, mode, payload, length), 0);
    net_done(&args);
}

void CORE(checkTerminalError)(JNIEnv *env, jclass type, jlong token) {
    REQUIRE_NET(env, channel_terminal_error, );
    check(env, core.channel_terminal_error(HANDLE(channel, token)->handle), 0);
}

jint CORE(disconnectKind)(JNIEnv *env, jclass type, jlong token) {
    allblue_channel_t *ch = HANDLE(channel, token)->handle;
    if (!core.channel_disconnect_reason)
        return core.channel_state(ch) == ALLBLUE_STATE_DISCONNECTED ? ALLBLUE_DISCONNECT_UNKNOWN : ALLBLUE_DISCONNECT_NONE;
    int32_t kind = ALLBLUE_DISCONNECT_NONE;
    check(env, core.channel_disconnect_reason(ch, &kind), 0);
    return kind;
}

void CORE(checkDisconnectDiagnostic)(JNIEnv *env, jclass type, jlong token) {
    if (core.channel_disconnect_diagnostic)
        check(env, core.channel_disconnect_diagnostic(HANDLE(channel, token)->handle), 0);
}

jint CORE(state)(JNIEnv *env, jclass type, jlong token) {
    return core.channel_state(HANDLE(channel, token)->handle);
}
jint CORE(maxPacketSize)(JNIEnv *env, jclass type, jlong token) {
    return (jint)core.channel_max_packet_size(HANDLE(channel, token)->handle);
}
void CORE(clear)(JNIEnv *env, jclass type, jlong token) {
    check(env, core.channel_clear_read_buffer(HANDLE(channel, token)->handle), 0);
}

jlong CORE(watch)(JNIEnv *env, jclass type, jlong token, jobject events, jboolean state) {
    subscription *sub = subscribe(env, events);
    if (!sub) return 0;
    allblue_channel_t *ch = HANDLE(channel, token)->handle;
    int status = state ? core.channel_watch_state(ch, on_state, sub, &sub->id)
                       : core.channel_watch(ch, on_data, sub, &sub->id);
    if (!check(env, status, 0)) { release(env, sub); return 0; }
    return TOKEN(sub);
}

jlong CORE(watchPackets)(JNIEnv *env, jclass type, jlong token, jobject events) {
    if (!core.channel_watch_packet_details && !core.channel_watch_packets) {
        raise_java(env, "java/lang/UnsupportedOperationException", "Native library lacks packet watching");
        return 0;
    }
    subscription *sub = subscribe(env, events);
    if (!sub) return 0;
    int status = core.channel_watch_packet_details
        ? core.channel_watch_packet_details(HANDLE(channel, token)->handle, on_detail, sub, &sub->id)
        : core.channel_watch_packets(HANDLE(channel, token)->handle, on_packet, sub, &sub->id);
    if (!check(env, status, 0)) { release(env, sub); return 0; }
    return TOKEN(sub);
}

void CORE(unwatch)(JNIEnv *env, jclass type, jlong token, jlong watch) {
    subscription *sub = HANDLE(subscription, watch);
    if (check(env, core.channel_unwatch(HANDLE(channel, token)->handle, sub->id), 0)) release(env, sub);
}

void CORE(flow)(JNIEnv *env, jclass type, jlong token, jobject events, jint credits, jint mtu) {
    channel *ch = HANDLE(channel, token);
    subscription *next = events ? subscribe(env, events) : NULL;
    if (events && !next) return;
    allblue_custom_flow_t config = flow_config(next, credits, mtu);
    // Clearing drains all invocations that still borrow the previous global reference.
    if (ch->parser && !check(env, core.channel_set_custom_flow(ch->handle, NULL), 0)) {
        release(env, next);
        return;
    }
    release(env, ch->parser);
    ch->parser = NULL;
    if (next && !check(env, core.channel_set_custom_flow(ch->handle, &config), 0)) {
        release(env, next);
        return;
    }
    ch->parser = next;
}

void CORE(close)(JNIEnv *env, jclass type, jlong token) {
    channel *ch = HANDLE(channel, token);
    check(env, core.channel_close(ch->handle), 0);
}

void CORE(free)(JNIEnv *env, jclass type, jlong token) {
    channel *ch = HANDLE(channel, token);
    core.channel_free(ch->handle);
    if (ch->sink) core.custom_sink_free(ch->sink);
    release(env, ch->parser);
    free(ch);
}
