#include "common.h"

struct Pairing {
    Api api;
    allblue_pairing_dialog_t *dialog;
    bool closing;
    size_t users;
};
static const napi_type_tag tag = { UINT64_C(0xb581873f728ad066), UINT64_C(0x9ca5e568eb1b82c4) };

static void close_dialog(Pairing *pairing) {
    if (pairing->dialog) pairing->api.allblue_pairing_dialog_free(pairing->dialog);
    pairing->dialog = NULL;
}

static void finalize(napi_env env, void *data, void *hint) {
    (void)env; (void)hint;
    close_dialog(data);
    free(data);
}

static Pairing *argument(napi_env env, napi_value token) {
    bool tagged = false;
    void *data;
    if (napi_check_object_type_tag(env, token, &tag, &tagged) != napi_ok || !tagged ||
            napi_get_value_external(env, token, &data) != napi_ok || !data ||
            !((Pairing *)data)->dialog || ((Pairing *)data)->closing) {
        fail(env, "Expected a live pairing dialog");
        return NULL;
    }
    return data;
}

int retain_pairing_dialog(napi_env env, Job *job, napi_value token) {
    Pairing *pairing = argument(env, token);
    if (!pairing || napi_create_reference(env, token, 1, &job->pairing_dialog_ref) != napi_ok) return 0;
    job->pairing_dialog = pairing->dialog;
    job->pairing_owner = pairing;
    ++pairing->users;
    return 1;
}

void release_pairing_dialog(napi_env env, Job *job) {
    Pairing *pairing = job->pairing_owner;
    if (!pairing) return;
    if (--pairing->users == 0 && pairing->closing) close_dialog(pairing);
    napi_delete_reference(env, job->pairing_dialog_ref);
}

napi_value pairing_create(napi_env env, napi_callback_info info) {
    napi_value arg, token;
    void *ctx;
    int64_t timeout;
    if (!get_args(env, info, 1, &arg, &ctx) || !number(env, arg, 1, UINT32_MAX, &timeout)) return NULL;
    Api *api = &((Binding *)ctx)->api;
    if (!api->allblue_request_access_with_pairing_dialog || !api->allblue_pairing_dialog_new ||
        !api->allblue_pairing_dialog_take || !api->allblue_pairing_dialog_reply ||
        !api->allblue_pairing_prompt_free || !api->allblue_pairing_dialog_cancel || !api->allblue_pairing_dialog_free) {
        napi_throw(env, js_error(env, ALLBLUE_ERR_UNSUPPORTED, "Native managed pairing is unavailable"));
        return NULL;
    }
    Pairing *pairing = calloc(1, sizeof(*pairing));
    if (!pairing) return fail(env, "Cannot allocate pairing dialog");
    pairing->api = *api;
    int status = api->allblue_pairing_dialog_new((uint32_t)timeout, &pairing->dialog);
    if (status) {
        free(pairing);
        napi_throw(env, js_error(env, status, api->allblue_last_error_message()));
        return NULL;
    }
    if (napi_create_external(env, pairing, finalize, NULL, &token) != napi_ok) {
        close_dialog(pairing);
        free(pairing);
        return fail(env, "Cannot retain pairing dialog");
    }
    if (napi_type_tag_object(env, token, &tag) != napi_ok) return fail(env, "Cannot tag pairing dialog");
    return token;
}

napi_value pairing_take(napi_env env, napi_callback_info info) {
    napi_value arg, value;
    if (!get_args(env, info, 1, &arg, NULL)) return NULL;
    Pairing *pairing = argument(env, arg);
    if (!pairing) return NULL;
    allblue_pairing_prompt_t *prompt = NULL;
    int status = pairing->api.allblue_pairing_dialog_take(pairing->dialog, &prompt);
    if (status) {
        napi_throw(env, js_error(env, status, pairing->api.allblue_last_error_message()));
        return NULL;
    }
    napi_get_undefined(env, &value);
    if (!prompt) return value;
    napi_value ticket;
    napi_create_bigint_uint64(env, prompt->ticket, &ticket);
    napi_create_object(env, &value);
    napi_set_named_property(env, value, "ticket", ticket);
    napi_set_named_property(env, value, "kind", integer(env, prompt->kind));
    set_text(env, value, "deviceId", prompt->device_id);
    set_text(env, value, "displayPin", prompt->display_pin);
    if (prompt->passkey_or_minus_one >= 0)
        napi_set_named_property(env, value, "passkey", integer(env, prompt->passkey_or_minus_one));
    pairing->api.allblue_pairing_prompt_free(prompt);
    return value;
}

napi_value pairing_reply(napi_env env, napi_callback_info info) {
    napi_value args[4], value;
    bool exact;
    int64_t decision;
    uint64_t ticket;
    if (!get_args(env, info, 4, args, NULL) ||
        napi_get_value_bigint_uint64(env, args[1], &ticket, &exact) != napi_ok || !exact ||
        !number(env, args[2], ALLBLUE_ERR_CANCELLED, 2, &decision))
        return fail(env, "Invalid pairing reply");
    Pairing *pairing = argument(env, args[0]);
    if (!pairing) return NULL;
    char *pin = decision == 2 ? string_copy(env, args[3]) : NULL;
    if (decision == 2 && !pin) return fail(env, "Invalid pairing PIN");
    int status = pairing->api.allblue_pairing_dialog_reply(pairing->dialog, ticket, (int32_t)decision, pin);
    free(pin);
    if (status) {
        napi_throw(env, js_error(env, status, pairing->api.allblue_last_error_message()));
        return NULL;
    }
    napi_get_undefined(env, &value);
    return value;
}

napi_value pairing_cancel(napi_env env, napi_callback_info info) {
    napi_value token;
    if (!get_args(env, info, 1, &token, NULL)) return NULL;
    Pairing *pairing = argument(env, token);
    if (pairing) pairing->api.allblue_pairing_dialog_cancel(pairing->dialog);
    return NULL;
}

napi_value pairing_close(napi_env env, napi_callback_info info) {
    napi_value token;
    if (!get_args(env, info, 1, &token, NULL)) return NULL;
    Pairing *pairing = argument(env, token);
    if (pairing) {
        pairing->closing = true;
        if (pairing->users) pairing->api.allblue_pairing_dialog_cancel(pairing->dialog);
        else close_dialog(pairing);
    }
    return NULL;
}
