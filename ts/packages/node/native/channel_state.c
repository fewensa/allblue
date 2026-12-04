#include "common.h"

void record_disconnect_reason(Channel *channel) {
    if (channel->disconnect_kind || !channel->raw || channel->freeing) return;
    if (!channel->api.allblue_channel_disconnect_reason) {
        if (channel->api.allblue_channel_state(channel->raw) == ALLBLUE_STATE_DISCONNECTED)
            channel->disconnect_kind = ALLBLUE_DISCONNECT_UNKNOWN;
        return;
    }
    int32_t reason = 0;
    if (channel->api.allblue_channel_disconnect_reason(channel->raw, &reason) || !reason) return;
    channel->disconnect_kind = reason;
    if (!channel->api.allblue_channel_disconnect_diagnostic) return;
    channel->disconnect_status = channel->api.allblue_channel_disconnect_diagnostic(channel->raw);
    if (channel->disconnect_status) {
        const char *message = channel->api.allblue_last_error_message();
        if (message) snprintf(channel->disconnect_message, sizeof(channel->disconnect_message), "%s", message);
    }
}

napi_value disconnect_reason(napi_env env, napi_callback_info info) {
    napi_value handle, value;
    if (!get_args(env, info, 1, &handle, NULL)) return NULL;
    Channel *channel = channel_arg(env, handle);
    if (!channel) return NULL;
    record_disconnect_reason(channel);
    if (!channel->disconnect_kind) {
        napi_get_undefined(env, &value);
        return value;
    }
    if (napi_create_object(env, &value) != napi_ok) return NULL;
    napi_set_named_property(env, value, "kind", integer(env, channel->disconnect_kind));
    if (channel->disconnect_status)
        napi_set_named_property(env, value, "status", integer(env, channel->disconnect_status));
    if (*channel->disconnect_message) set_text(env, value, "message", channel->disconnect_message);
    return value;
}
