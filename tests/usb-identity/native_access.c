/* Run against the unmodified Linux shared library. A harmless non-USB file
 * exercises the existing borrowed-FD handoff and owned-result failure paths. */
#include <allblue/allblue.h>
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <string.h>
#include <unistd.h>

static void check_fd_handoff(int interactive) {
    int fd = open("/dev/null", O_RDONLY);
    assert(fd >= 0);
    char id[] = "captured-attachment";
    char serial[] = "duplicate";
    allblue_usb_open_opts_t usb = {.struct_size=sizeof(usb), .vid=0x1209, .pid=1, .device_id=id,
        .serial_number=serial, .android_fd=fd, .interface_number=1, .in_endpoint=-1, .out_endpoint=-1};
    allblue_endpoint_t ep = {.struct_size=sizeof(ep), .kind=ALLBLUE_TRANSPORT_USB, .options=&usb};
    allblue_access_request_t req = {.struct_size=sizeof(req), .operation=ALLBLUE_ACCESS_OPEN, .endpoint=&ep};
    allblue_access_result_t *access = NULL;
    assert((interactive ? allblue_request_access(&req, &access) : allblue_access_status(&req, &access)) == ALLBLUE_OK);
    assert(allblue_access_result_status(access) == ALLBLUE_ACCESS_READY);
    const allblue_endpoint_t *target = allblue_access_result_endpoint(access);
    assert(target && target->kind == ep.kind);
    const allblue_usb_open_opts_t *prepared = target->options;
    const int owned = prepared->android_fd;
    assert(owned >= 0 && owned != fd && close(fd) == 0);
    id[0] = serial[0] = 'x';
    assert(!strcmp(prepared->device_id, "captured-attachment") && !strcmp(prepared->serial_number, "duplicate"));
    int flags = fcntl(owned, F_GETFD);
    assert(flags >= 0 && (flags & FD_CLOEXEC));
    allblue_channel_t *ch = NULL;
    allblue_open_options_t opts = {.struct_size=sizeof(opts)};
    allblue_open_control_t *cancel = NULL;
    assert(allblue_open_control_new(NULL, &cancel) == ALLBLUE_OK);
    allblue_open_control_cancel(cancel);
    opts.control = cancel;
    assert(allblue_open_with_options(target, &opts, &ch) == ALLBLUE_ERR_CANCELLED && !ch);
    allblue_open_control_free(cancel);
    opts.control = NULL;
    assert(allblue_open_with_options(target, &opts, &ch) == ALLBLUE_ERR_INVALID_ARG && !ch);
    assert(fcntl(owned, F_GETFD) >= 0);
    allblue_access_result_free(access);
    assert(fcntl(owned, F_GETFD) == -1 && errno == EBADF);
}

static void check_cancelled_discovery(void) {
    allblue_open_control_t *control = NULL;
    allblue_discover_watcher_t *watcher = NULL;
    assert(allblue_open_control_new(NULL, &control) == ALLBLUE_OK);
    allblue_open_control_cancel(control);
    assert(allblue_discover_watcher_open_with_access(ALLBLUE_TRANSPORT_USB, 32, 1, control,
            NULL, NULL, &watcher) == ALLBLUE_ERR_CANCELLED);
    assert(!watcher);
    uint8_t active = 1;
    assert(allblue_is_discovering(ALLBLUE_TRANSPORT_USB, &active) == ALLBLUE_OK && !active);
    allblue_open_control_free(control);
}

int main(void) {
    check_fd_handoff(0);
    check_fd_handoff(1);
    check_cancelled_discovery();
}
