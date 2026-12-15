#include "allblue/allblue.h"

allblue_status_t allblue_discover_net_with_access(
    const allblue_net_discovery_options_t *opts, uint8_t interactive,
    const allblue_open_control_t *control, allblue_net_device_fn on_device,
    void *user_data, allblue_discoverer_t **out) {
    (void)opts;
    (void)control;
    (void)on_device;
    (void)user_data;
    *out = NULL;
    // Return distinct errors so Dart can observe the interaction flag at the ABI.
    return interactive ? ALLBLUE_ERR_CANCELLED : ALLBLUE_ERR_PERMISSION;
}

const char *allblue_net_service_instance_name(const allblue_net_detail_t *detail) {
    (void)detail;
    return NULL;
}
