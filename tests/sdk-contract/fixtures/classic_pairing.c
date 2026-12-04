#define _POSIX_C_SOURCE 200809L
#include "../../../c/examples/loopback_driver.h"
#include <dlfcn.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

enum { WAITING = 99 };
static atomic_uint approved;
static struct loopback_driver driver;

static unsigned known_peer(const char *id) {
    if (!id) return 0;
    const char *peers[] = {
        "00:11:22:33:44:55", "00:11:22:33:44:66", "00:11:22:33:44:67", "00:11:22:33:44:68"
    };
    for (unsigned i = 0; i < sizeof(peers) / sizeof(*peers); ++i)
        if (!strcmp(id, peers[i])) return 1u << i;
    return 0;
}
static bool has_callback(const allblue_access_request_t *request) {
    return request->struct_size >= offsetof(allblue_access_request_t, challenge) + sizeof(request->challenge)
        && request->challenge != NULL;
}

struct allblue_pairing_dialog_t {
    atomic_int decision;
    atomic_int available;
    uint32_t timeout;
    char *peer;
    int prompt_kind;
};

struct allblue_access_result_t {
    int32_t state;
    allblue_endpoint_t target;
    allblue_classic_open_opts_t classic;
    char *peer;
};

int32_t allblue_pairing_dialog_new(uint32_t timeout, allblue_pairing_dialog_t **out) {
    *out = calloc(1, sizeof(**out));
    if (!*out) return ALLBLUE_ERR_INTERNAL;
    atomic_init(&(*out)->decision, WAITING);
    atomic_init(&(*out)->available, 0);
    (*out)->timeout = timeout;
    return ALLBLUE_OK;
}

void allblue_pairing_dialog_cancel(const allblue_pairing_dialog_t *token) {
    allblue_pairing_dialog_t *dialog = (allblue_pairing_dialog_t *)token;
    int waiting = WAITING;
    (void)atomic_compare_exchange_strong(&dialog->decision, &waiting, ALLBLUE_ERR_CANCELLED);
}

void allblue_pairing_dialog_free(allblue_pairing_dialog_t *dialog) {
    if (dialog) free(dialog->peer);
    free(dialog);
}

int32_t allblue_pairing_dialog_take(const allblue_pairing_dialog_t *token, allblue_pairing_prompt_t **out) {
    allblue_pairing_dialog_t *dialog = (allblue_pairing_dialog_t *)token;
    *out = NULL;
    if (atomic_exchange(&dialog->available, 0) == 1) {
        *out = malloc(sizeof(**out));
        if (!*out) return ALLBLUE_ERR_INTERNAL;
        **out = (allblue_pairing_prompt_t){.ticket = 57, .kind = dialog->prompt_kind,
            .passkey_or_minus_one = dialog->prompt_kind == 2 ? 321456 : -1,
            .device_id = dialog->peer, .display_pin = dialog->prompt_kind == 3 ? "0042" : NULL};
    }
    return ALLBLUE_OK;
}

void allblue_pairing_prompt_free(allblue_pairing_prompt_t *prompt) { free(prompt); }

int32_t allblue_pairing_dialog_reply(const allblue_pairing_dialog_t *token, uint64_t ticket,
        int32_t decision, const char *pin) {
    allblue_pairing_dialog_t *dialog = (allblue_pairing_dialog_t *)token;
    int waiting = WAITING;
    if (ticket != 57) return ALLBLUE_ERR_NOT_FOUND;
    if (decision == 2 && (dialog->prompt_kind != 1 || !pin || strcmp(pin, "1234") != 0)) return ALLBLUE_ERR_INVALID_ARG;
    if (decision == 1 && dialog->prompt_kind == 1) return ALLBLUE_ERR_INVALID_ARG;
    return atomic_compare_exchange_strong(&dialog->decision, &waiting, decision)
        ? ALLBLUE_OK : ALLBLUE_ERR_NOT_FOUND;
}

static uint64_t milliseconds(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (uint64_t)now.tv_sec * 1000 + (uint64_t)now.tv_nsec / 1000000;
}

int32_t allblue_request_access_with_pairing_dialog(const allblue_access_request_t *request,
        const allblue_pairing_dialog_t *token, allblue_access_result_t **out) {
    allblue_pairing_dialog_t *dialog = (allblue_pairing_dialog_t *)token;
    *out = NULL;
    if (request->operation != ALLBLUE_ACCESS_PAIR || !request->endpoint ||
            request->endpoint->kind != ALLBLUE_TRANSPORT_CLASSIC)
        return ALLBLUE_ERR_INVALID_ARG;
    const allblue_classic_open_opts_t *target = request->endpoint->options;
    if (request->control || has_callback(request) || !target || !target->device_id) return ALLBLUE_ERR_INVALID_ARG;
    if (!strcmp(target->device_id, "00:11:22:33:44:69")) return ALLBLUE_ERR_UNSUPPORTED;
    dialog->peer = strdup(target->device_id);
    if (!dialog->peer) return ALLBLUE_ERR_INTERNAL;
    dialog->prompt_kind = !strcmp(dialog->peer, "00:11:22:33:44:66") ? 1
        : !strcmp(dialog->peer, "00:11:22:33:44:67") ? 3 : 2;
    if (!strcmp(dialog->peer, "00:11:22:33:44:68")) {
        int waiting = WAITING;
        (void)atomic_compare_exchange_strong(&dialog->decision, &waiting, 1);
    } else {
        atomic_store(&dialog->available, 1);
    }
    uint64_t deadline = milliseconds() + dialog->timeout;
    while (atomic_load(&dialog->decision) == WAITING) {
        if (milliseconds() >= deadline) {
            int waiting = WAITING;
            (void)atomic_compare_exchange_strong(&dialog->decision, &waiting, ALLBLUE_ERR_TIMEOUT);
            break;
        }
        nanosleep(&(const struct timespec){0, 1000000}, NULL);
    }

    *out = calloc(1, sizeof(**out));
    if (!*out) return ALLBLUE_ERR_INTERNAL;
    int decision = atomic_load(&dialog->decision);
    (*out)->state = decision == 1 || decision == 2 ? ALLBLUE_ACCESS_READY
        : decision == ALLBLUE_ERR_TIMEOUT ? ALLBLUE_ACCESS_TIMEOUT
        : decision == ALLBLUE_ERR_CANCELLED ? ALLBLUE_ACCESS_CANCELLED : ALLBLUE_ACCESS_DENIED;
    if (decision == 1 || decision == 2) {
        atomic_fetch_or(&approved, known_peer(dialog->peer));
        (*out)->peer = strdup(dialog->peer);
        if (!(*out)->peer) {
            free(*out);
            *out = NULL;
            return ALLBLUE_ERR_INTERNAL;
        }
        (*out)->classic = *target;
        (*out)->classic.device_id = (*out)->peer;
        (*out)->target = *request->endpoint;
        (*out)->target.options = &(*out)->classic;
    }
    return ALLBLUE_OK;
}

allblue_status_t allblue_access_status(const allblue_access_request_t *request, allblue_access_result_t **out) {
    *out = NULL;
    if (request->operation != ALLBLUE_ACCESS_PAIR || has_callback(request))
        return ALLBLUE_ERR_INVALID_ARG;
    *out = calloc(1, sizeof(**out));
    if (!*out) return ALLBLUE_ERR_INTERNAL;
    (*out)->state = ALLBLUE_ACCESS_PAIRING_NEEDED;
    return ALLBLUE_OK;
}

int32_t allblue_access_result_status(const allblue_access_result_t *result) { return result->state; }
const allblue_endpoint_t *allblue_access_result_endpoint(const allblue_access_result_t *result) {
    return result->target.options ? &result->target : NULL;
}
void allblue_access_result_free(allblue_access_result_t *result) {
    if (result) free(result->peer);
    free(result);
}


// Use real native I/O after a fixture-approved target is opened noninteractively.
allblue_status_t allblue_open_with_options(const allblue_endpoint_t *endpoint,
        const allblue_open_options_t *options, allblue_channel_t **out) {
    if (!getenv("ALLBLUE_PAIRING_PEER_CASES") || !endpoint || endpoint->kind != ALLBLUE_TRANSPORT_CLASSIC) {
        typedef allblue_status_t (*open_opts)(const allblue_endpoint_t *,
            const allblue_open_options_t *, allblue_channel_t **);
        open_opts real = (open_opts)dlsym(RTLD_NEXT, "allblue_open_with_options");
        return real ? real(endpoint, options, out) : ALLBLUE_ERR_INTERNAL;
    }
    const allblue_classic_open_opts_t *classic = endpoint->options;
    if (!out || !classic || (options && options->interactive)) return ALLBLUE_ERR_INVALID_ARG;
    *out = NULL;
    if (!(atomic_load(&approved) & known_peer(classic->device_id))) return ALLBLUE_ERR_NOT_FOUND;
    allblue_custom_driver_vtable_t table = loopback_table(&driver);
    return allblue_open_custom(&table, 0, ALLBLUE_WRITE_CHUNKED, out);
}
