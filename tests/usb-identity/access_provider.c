/* Hosted model of an attachment-scoped Android grant. Consumers call the public
 * ABI, and use an actual native channel to exchange a receipt with the selected
 * simulated target. The Android Java/NDK host has independent tests. */
#include <allblue/allblue.h>
#include <stdlib.h>
#include <string.h>

int fixture_index(const allblue_usb_open_opts_t *);
int fixture_granted(int);
void fixture_grant(int);
const char *fixture_id(int);

struct allblue_access_result_t {
    allblue_access_state_t status;
    allblue_endpoint_t target;
    allblue_usb_open_opts_t usb;
};

static allblue_access_state_t permission(const allblue_usb_open_opts_t *ep, int interactive) {
    int index = fixture_index(ep);
    if (index < 0) return ALLBLUE_ACCESS_UNAVAILABLE;
    if (ep->android_fd >= 0) return ALLBLUE_ACCESS_UNKNOWN; /* standard flow supplies no FD */
    if (!getenv("USB_FIXTURE_ACCESS") || fixture_granted(index)) return ALLBLUE_ACCESS_READY;
    if (!interactive) return ALLBLUE_ACCESS_PERMISSION_NEEDED;
    const char *reply = getenv("USB_FIXTURE_REPLY");
    if (reply && !strcmp(reply, "denied")) return ALLBLUE_ACCESS_DENIED;
    if (reply && !strcmp(reply, "timeout")) return ALLBLUE_ACCESS_TIMEOUT;
    fixture_grant(index);
    return ALLBLUE_ACCESS_READY;
}

static allblue_status_t access_result(const allblue_access_request_t *r, int interactive,
                                      allblue_access_result_t **out) {
    *out = NULL;
    if (!r) return ALLBLUE_ERR_INVALID_ARG;
    if (r->operation == ALLBLUE_ACCESS_DISCOVER && r->transport == ALLBLUE_TRANSPORT_USB) {
        *out = calloc(1, sizeof(**out));
        if (!*out) return ALLBLUE_ERR_IO;
        (*out)->status = ALLBLUE_ACCESS_READY;
        return ALLBLUE_OK;
    }
    if (r->operation != ALLBLUE_ACCESS_OPEN || !r->endpoint ||
        r->endpoint->kind != ALLBLUE_TRANSPORT_USB || !r->endpoint->options)
        return ALLBLUE_ERR_INVALID_ARG;
    const allblue_usb_open_opts_t *usb = r->endpoint->options;
    allblue_access_result_t *result = calloc(1, sizeof(*result));
    if (!result) return ALLBLUE_ERR_IO;
    result->status = permission(usb, interactive);
    if (result->status == ALLBLUE_ACCESS_READY) {
        result->usb = *usb;
        result->usb.device_id = fixture_id(fixture_index(usb));
        result->usb.serial_number = usb->serial_number ? "duplicate" : NULL;
        result->target = *r->endpoint;
        result->target.options = &result->usb;
    }
    *out = result;
    return ALLBLUE_OK;
}
allblue_status_t allblue_request_access(const allblue_access_request_t *r, allblue_access_result_t **out) {
    return access_result(r, 1, out);
}
allblue_status_t allblue_access_status(const allblue_access_request_t *r, allblue_access_result_t **out) {
    return access_result(r, 0, out);
}
int32_t allblue_access_result_status(const allblue_access_result_t *r) { return r->status; }
const allblue_endpoint_t *allblue_access_result_endpoint(const allblue_access_result_t *r) {
    return r->target.options ? &r->target : NULL;
}
void allblue_access_result_free(allblue_access_result_t *r) { free(r); }
allblue_status_t allblue_open_with_options(const allblue_endpoint_t *ep, const allblue_open_options_t *opts,
                                          allblue_channel_t **out) {
    *out = NULL;
    if (!ep || ep->kind != ALLBLUE_TRANSPORT_USB || !ep->options) return ALLBLUE_ERR_INVALID_ARG;
    switch (permission(ep->options, opts && opts->interactive)) {
        case ALLBLUE_ACCESS_READY: return allblue_open_usb(ep->options, out);
        case ALLBLUE_ACCESS_TIMEOUT: return ALLBLUE_ERR_TIMEOUT;
        case ALLBLUE_ACCESS_UNAVAILABLE: return ALLBLUE_ERR_NOT_FOUND;
        default: return ALLBLUE_ERR_PERMISSION;
    }
}
allblue_status_t allblue_open_prepared_with_control(int32_t kind, const void *opts,
        const allblue_open_control_t *control, allblue_channel_t **out) {
    (void)control;
    if (kind != ALLBLUE_TRANSPORT_USB) return ALLBLUE_ERR_INVALID_ARG;
    return allblue_open_usb(opts, out);
}
