#include <allblue/allblue.h>
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

#if defined(HAS_NET) && defined(__linux__)
static void set_network(const char *fixture, const char *network) {
    char path[4096];
    int length = snprintf(path, sizeof(path), "%s/current", fixture);
    assert(length > 0 && (size_t)length < sizeof(path));
    char next[4096];
    length = snprintf(next, sizeof(next), "%s/next", fixture);
    assert(length > 0 && (size_t)length < sizeof(next));
    FILE *file = fopen(next, "w");
    assert(file);
    assert(fputs(network, file) >= 0);
    assert(fclose(file) == 0);
    assert(rename(next, path) == 0);
}

static void cancel_join(const allblue_wifi_info_t *info, void *token) {
    assert(info);
    allblue_wifi_cancel(token);
}

static void expect_state(allblue_wifi_state_watch_t *watch, int32_t expected) {
    int32_t state = -9;
    assert(allblue_wifi_state_next(watch, 4000, &state) == ALLBLUE_OK);
    assert(state == expected);
}
#endif

void test_wifi_state(void) {
    allblue_wifi_state_watch_t *invalid = NULL;
#if defined(HAS_NET) && defined(__linux__)
    const char *fixture = getenv("ALLBLUE_WIFI_STATE_FIXTURE");
    if (!fixture) return;
    allblue_wifi_session_t *session = NULL;
    allblue_wifi_state_watch_t *first = NULL, *second = NULL;
    allblue_wifi_config_t config = {.struct_size = sizeof(config), .ssid = "Printer"};

    assert(allblue_wifi_session_watch_state(NULL, &invalid) == ALLBLUE_ERR_INVALID_ARG);
    assert(allblue_wifi_connect(&config, NULL, NULL, &session) == ALLBLUE_OK);
    assert(allblue_wifi_session_watch_state(session, &first) == ALLBLUE_OK);
    expect_state(first, ALLBLUE_WIFI_HOTSPOT_CONNECTED);
    assert(allblue_wifi_session_watch_state(session, &second) == ALLBLUE_OK);
    expect_state(second, ALLBLUE_WIFI_HOTSPOT_CONNECTED);
    set_network(fixture, "--\n");
    expect_state(first, ALLBLUE_WIFI_HOTSPOT_UNKNOWN);
    expect_state(second, ALLBLUE_WIFI_HOTSPOT_UNKNOWN);
    allblue_wifi_state_cancel(second);
    expect_state(second, -1);
    allblue_wifi_state_free(second);
    set_network(fixture, "Printer\n");
    expect_state(first, ALLBLUE_WIFI_HOTSPOT_CONNECTED);
    set_network(fixture, "Office\n");
    expect_state(first, ALLBLUE_WIFI_HOTSPOT_LOST);
    expect_state(first, -1);
    allblue_wifi_state_free(first);
    assert(allblue_wifi_session_close(session) == ALLBLUE_OK);

    assert(allblue_wifi_connect(&config, NULL, NULL, &session) == ALLBLUE_OK);
    assert(allblue_wifi_session_watch_state(session, &first) == ALLBLUE_OK);
    assert(allblue_wifi_session_close(session) == ALLBLUE_OK);
    expect_state(first, -1);
    allblue_wifi_state_free(first);

    allblue_wifi_cancellation_t *token = allblue_wifi_cancellation_new();
    config.cancellation = token;
    assert(allblue_wifi_connect(&config, cancel_join, token, &session) == ALLBLUE_ERR_CANCELLED);
    assert(!session);
    allblue_wifi_cancellation_free(token);
    char path[4096];
    int length = snprintf(path, sizeof(path), "%s/current", fixture);
    assert(length > 0 && (size_t)length < sizeof(path));
    assert(!fopen(path, "r"));
#elif !defined(HAS_NET)
    assert(allblue_wifi_session_watch_state(NULL, &invalid) == ALLBLUE_ERR_UNSUPPORTED);
    assert(!invalid);
    int32_t state = 0;
    assert(allblue_wifi_state_next(NULL, 0, &state) == ALLBLUE_ERR_UNSUPPORTED);
    assert(state == -1);
#else
    (void)invalid;
#endif
}
