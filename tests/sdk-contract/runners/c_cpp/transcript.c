#define _POSIX_C_SOURCE 200809L
#include "sdk.h"
#include <limits.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <threads.h>
#include <time.h>

static const char *current_case, *operation;
#define CHECK(test)                                                                                          \
    do {                                                                                                     \
        if (!(test)) {                                                                                       \
            fprintf(stderr, "%s %s: %s failed\n", current_case, operation, #test);                           \
            exit(1);                                                                                         \
        }                                                                                                    \
    } while (0)
#define IS(name) (strcmp(operation, name) == 0)
extern int32_t contract_missing_ff03_mode(void);

enum { LIMIT = 4096 };

static size_t decode(const char *text, uint8_t *buf) {
    if (!strcmp(text, "-"))
        return 0;
    size_t n = strlen(text);
    CHECK(n % 2 == 0 && n <= LIMIT * 2);
    for (size_t i = 0; i < n; i += 2) {
        char pair[] = {text[i], text[i + 1], 0}, *end;
        buf[i / 2] = (uint8_t)strtol(pair, &end, 16);
        CHECK(!*end);
    }
    return n / 2;
}
static void compare(const uint8_t *buf, size_t n, const char *hex) {
    uint8_t expected[LIMIT];
    CHECK(decode(hex, expected) == n && !memcmp(buf, expected, n));
}
typedef struct {
    mtx_t lock;
    cnd_t cond;
    uint8_t bytes[LIMIT], id;
    size_t len;
} Inbox;
static void received(const uint8_t *b, size_t n, void *ctx) {
    Inbox *in = ctx;
    mtx_lock(&in->lock);
    CHECK(n <= LIMIT - in->len);
    memcpy(in->bytes + in->len, b, n);
    in->len += n;
    cnd_broadcast(&in->cond);
    mtx_unlock(&in->lock);
}
static void report(uint8_t id, const uint8_t *b, size_t n, void *ctx) {
    Inbox *in = ctx;
    in->id = id;
    received(b, n, ctx);
}
static void take(Inbox *in, const char *hex) {
    uint8_t expected[LIMIT];
    size_t n = decode(hex, expected);
    struct timespec deadline;
    CHECK(timespec_get(&deadline, TIME_UTC) == TIME_UTC);
    deadline.tv_sec += 2;
    mtx_lock(&in->lock);
    while (in->len < n) {
        int status = cnd_timedwait(&in->cond, &in->lock, &deadline);
        CHECK(status == thrd_success || (status == thrd_timedout && in->len >= n));
    }
    CHECK(n <= in->len && !memcmp(in->bytes, expected, n));
    in->len -= n;
    memmove(in->bytes, in->bytes + n, in->len);
    mtx_unlock(&in->lock);
}
static void state(int32_t value, void *ctx) {
    if (value == ALLBLUE_STATE_DISCONNECTED)
        atomic_store((atomic_int *)ctx, 1);
}
typedef struct {
    Sdk *sdk;
    Peer *peer;
    Inbox inbox[8];
    uint16_t port;
    atomic_int net_count;
    int net_read;
    uint8_t payload[3][LIMIT];
    size_t sizes[3];
    char instance[128], hostname[128], service[128];
    atomic_int disconnected;
    int delay, closing;
    thrd_t closer;
    double elapsed;
} Case;
/* Each subscription has one ordered producer. Publish copied callback data before incrementing count. */
void net_payload(void *ctx, const char *host, uint16_t port, const uint8_t *b, size_t n) {
    Case *c = ctx;
    int index = atomic_load(&c->net_count);
    CHECK(index < 3 && n <= LIMIT && host && !strcmp(host, "127.0.0.1") && port == c->port);
    memcpy(c->payload[index], b, n);
    c->sizes[index] = n;
    atomic_fetch_add(&c->net_count, 1);
}
static void datagram(const allblue_packet_detail_t *p, void *ctx) {
    net_payload(ctx, p->remote_ip, p->remote_port, p->data, p->length);
}
void net_service(void *ctx, const char *host, uint16_t port, const char *instance,
                 const char *hostname, const char *service, int txt_ok) {
    Case *c = ctx;
    CHECK(txt_ok && host && !strcmp(host, "127.0.0.1") && port == c->port && instance && hostname && service);
    snprintf(c->instance, sizeof(c->instance), "%s", instance);
    snprintf(c->hostname, sizeof(c->hostname), "%s", hostname);
    snprintf(c->service, sizeof(c->service), "%s", service);
    atomic_fetch_add(&c->net_count, 1);
}
static int close_later(void *ctx) {
    Case *c = ctx;
    struct timespec delay = {c->delay / 1000, (c->delay % 1000) * 1000000L};
    while (thrd_sleep(&delay, &delay) == -1) {
    }
    if (sdk_close(c->sdk))
        abort();
    return 0;
}
static double now(void) {
    struct timespec ts;
    CHECK(clock_gettime(CLOCK_MONOTONIC, &ts) == 0);
    return ts.tv_sec * 1000.0 + ts.tv_nsec / 1000000.0;
}
static int cancel_join(void *token) {
    const char *path = getenv("CONTRACT_WIFI_PENDING");
    CHECK(path);
    double deadline = now() + 3000;
    for (;;) {
        FILE *marker = fopen(path, "r");
        if (marker) { fclose(marker); break; }
        CHECK(now() < deadline);
        thrd_sleep(&(struct timespec){0, 5000000L}, NULL);
    }
    allblue_wifi_cancel(token);
    return 0;
}
static int variant(const char *name) {
    static const struct {
        const char *name;
        int code;
    } errors[] = {{"InvalidArg", ALLBLUE_ERR_INVALID_ARG},
                  {"NotFound", ALLBLUE_ERR_NOT_FOUND},
                  {"Permission", ALLBLUE_ERR_PERMISSION},
                  {"Timeout", ALLBLUE_ERR_TIMEOUT},
                  {"Disconnected", ALLBLUE_ERR_DISCONNECTED},
                  {"PacketTooBig", ALLBLUE_ERR_PACKET_TOO_BIG},
                  {"Unsupported", ALLBLUE_ERR_UNSUPPORTED},
                  {"Busy", ALLBLUE_ERR_BUSY},
                  {"Io", ALLBLUE_ERR_IO},
                  {"Internal", ALLBLUE_ERR_INTERNAL}, {"Cancelled", ALLBLUE_ERR_CANCELLED}};
    for (size_t i = 0; i < sizeof(errors) / sizeof(errors[0]); ++i)
        if (!strcmp(errors[i].name, name))
            return errors[i].code;
    abort();
}
/* Hex payloads and variant names share the argument list with decimal fields. */
static int decimal(const char *arg) {
    if (!arg)
        return 0;
    char *end;
    long value = strtol(arg, &end, 10);
    return !*end && value >= INT_MIN && value <= INT_MAX ? (int)value : 0;
}
static void execute(Case *c, char **args) {
    Sdk *s = c->sdk;
    Peer *p = c->peer;
    uint8_t b[LIMIT], id = 0;
    size_t n = 0;
    const char *a = args[1], *v = args[2], *z = args[3];
    int i = decimal(a), j = decimal(v), k = decimal(z);
    if (IS("OPEN_CHANNEL") || IS("OPEN_CHANNEL_WITHOUT_FF03")) {
        if (IS("OPEN_CHANNEL_WITHOUT_FF03")) {
            CHECK(j == ALLBLUE_WRITE_IVT_FF03);
            j = contract_missing_ff03_mode();
        }
        c->peer = contract_new(k);
        CHECK(!sdk_open(s, c->peer, i, j));
    } else if (IS("OPEN_TCP")) {
        CHECK(!sdk_open_tcp(s, (uint16_t)i));
    } else if (IS("OPEN_UDP") || IS("OPEN_MDNS") || IS("OPEN_PROBE")) {
        c->port = (uint16_t)i;
        if (IS("OPEN_UDP")) CHECK(!sdk_open_udp(s, c->port, datagram, c));
        else CHECK(!sdk_discover(s, c->port, (uint16_t)j, c));
    } else if (IS("ASSERT_DATAGRAM") || IS("ASSERT_PROBE_RESPONSE") || IS("ASSERT_DNS_SD")) {
        const double deadline = now() + 3000;
        while (atomic_load(&c->net_count) <= c->net_read && now() < deadline) thrd_yield();
        CHECK(atomic_load(&c->net_count) > c->net_read);
        if (IS("ASSERT_DNS_SD")) {
            compare((uint8_t *)c->instance, strlen(c->instance), a);
            CHECK(!strcmp(c->hostname, v) && !strcmp(c->service, z));
        } else compare(c->payload[c->net_read], c->sizes[c->net_read], a);
        c->net_read++;
    } else if (IS("OPEN_RADIO")) {
        return;
    } else if (IS("ASSERT_WIFI_AP")) {
        CHECK(sdk_wifi_ap(i, j, k));
    } else if (IS("ASSERT_WIFI_CURRENT")) {
        CHECK(sdk_wifi_current());
    } else if (IS("ASSERT_WIFI_CANCEL")) {
        allblue_wifi_cancellation_t *token = allblue_wifi_cancellation_new();
        thrd_t signal;
        CHECK(token && thrd_create(&signal, cancel_join, token) == thrd_success);
        int status = sdk_wifi_connect(token);
        thrd_join(signal, NULL);
        allblue_wifi_cancellation_free(token);
        CHECK(status == i);
    } else if (IS("DELAY_READ")) {
        struct timespec delay = {i / 1000, (i % 1000) * 1000000L};
        while (thrd_sleep(&delay, &delay) == -1) {}
    } else if (IS("OPEN_HID")) {
        c->peer = contract_new(0);
        CHECK(!sdk_hid_open(s, c->peer, i));
    } else if (IS("WATCH_OPEN")) {
        CHECK(!sdk_watch(s, i, received, &c->inbox[i]));
    } else if (IS("WATCH_CLOSE")) {
        CHECK(!sdk_unwatch(s, i));
    } else if (IS("WATCH_STATE_OPEN")) {
        CHECK(!sdk_state_watch(s, state, &c->disconnected));
    } else if (IS("ASSERT_DISCONNECTED_EVENT")) {
        contract_join(p);
        double deadline = now() + 2000;
        while (!atomic_load(&c->disconnected)) {
            CHECK(now() < deadline);
            thrd_sleep(&(struct timespec){0, 1000000L}, NULL);
        }
    } else if (IS("PEER_PUSH_RX")) {
        n = decode(a, b);
        allblue_contract_peer_push_rx(p, b, n);
    } else if (IS("PEER_PUSH_FLOW")) {
        n = decode(a, b);
        allblue_contract_peer_push_flow(p, b, n);
    } else if (IS("PEER_SCHEDULE_RX")) {
        n = decode(v, b);
        allblue_contract_peer_schedule_rx(p, i, b, n);
    } else if (IS("PEER_SCHEDULE_FLOW")) {
        n = decode(v, b);
        allblue_contract_peer_schedule_flow(p, i, b, n);
    } else if (IS("PEER_FLOW_AFTER_TX")) {
        n = decode(v, b);
        contract_flow_after_tx(p, i, b, n);
    } else if (IS("PEER_READY"))
        allblue_contract_peer_set_write_ready(p, i);
    else if (IS("PEER_SCHEDULE_READY"))
        allblue_contract_peer_schedule_write_ready(p, i);
    else if (IS("SCHEDULE_DISCONNECT"))
        allblue_contract_peer_schedule_disconnect(p, i);
    else if (IS("SCHEDULE_CLOSE")) {
        CHECK(!c->closing);
        c->closing = 1;
        c->delay = i;
        CHECK(thrd_create(&c->closer, close_later, c) == thrd_success);
    } else if (IS("PEER_TX_RULE"))
        allblue_contract_peer_set_tx_rule(p, i, j, 0);
    else if (IS("CLEAR_READ_BUFFER")) {
        CHECK(!sdk_clear(s));
    } else if (IS("ASSERT_TRY_READ")) {
        CHECK(!sdk_poll(s, b, i, &n));
        compare(b, n, v);
    } else if (IS("ASSERT_READ")) {
        CHECK(!sdk_read(s, b, i, j, &n));
        compare(b, n, z);
    } else if (IS("ASSERT_READ_EXACT")) {
        CHECK(!sdk_exact(s, b, i, j));
        compare(b, i, z);
    } else if (IS("ASSERT_WATCH_NEXT"))
        take(&c->inbox[i], v);
    else if (IS("ASSERT_READ_STATUS")) {
        CHECK(sdk_read(s, b, i, j, &n) == k);
    } else if (IS("ASSERT_EXACT_STATUS")) {
        CHECK(sdk_exact(s, b, i, j) == k);
    } else if (IS("ASSERT_NET_TRANSPORT")) {
        CHECK(sdk_net_transport() == i);
    } else if (IS("ASSERT_ELAPSED")) {
        CHECK(c->elapsed >= i && c->elapsed < j);
    } else if (IS("ASSERT_WRITE")) {
        n = decode(a, b);
        CHECK(sdk_write(s, b, n) == j);
    } else if (IS("ASSERT_WRITE_ERROR")) {
        n = decode(a, b);
        int actual = sdk_write(s, b, n);
        CHECK(actual == k && actual == variant(v));
        const char *message = sdk_message(s);
        CHECK(message && *message);
    } else if (IS("ASSERT_PACKET")) {
        CHECK(!allblue_contract_peer_pop_tx_packet(p, b, LIMIT, &n));
        compare(b, n, a);
    } else if (IS("ASSERT_TX_EMPTY")) {
        CHECK(allblue_contract_peer_pop_tx_packet(p, b, LIMIT, &n) == -4);
    } else if (IS("SET_CUSTOM_FLOW")) {
        CHECK(!sdk_flow(s, i, j));
    } else if (IS("UNSET_CUSTOM_FLOW")) {
        CHECK(!sdk_flow(s, -1, 0));
    } else if (IS("ASSERT_CLOSE")) {
        CHECK(!sdk_close(s));
    } else if (IS("HID_OUTPUT")) {
        size_t len = decode(v, b);
        CHECK(!sdk_output(s, i, b, len, &n) && n == len);
    } else if (IS("ASSERT_OUTPUT")) {
        CHECK(!allblue_contract_hid_peer_pop_output(p, &id, b, LIMIT, &n) && id == i);
        compare(b, n, v);
    } else if (IS("PEER_INPUT")) {
        n = decode(v, b);
        allblue_contract_hid_peer_push_input(p, i, b, n);
    } else if (IS("ASSERT_INPUT")) {
        CHECK(!sdk_input(s, &id, b, i, 1000, &n) && id == j);
        compare(b, n, z);
    } else if (IS("HID_SEND_FEATURE")) {
        n = decode(v, b);
        CHECK(!sdk_send(s, i, b, n));
    } else if (IS("ASSERT_FEATURE")) {
        CHECK(!sdk_feature(s, i, b, LIMIT, &n));
        compare(b, n, v);
    } else if (IS("ASSERT_FEATURE_STATUS")) {
        CHECK(sdk_feature(s, i, b, LIMIT, &n) == j);
    } else if (IS("HID_WATCH")) {
        CHECK(!sdk_hid_watch(s, report, &c->inbox[0]));
    } else if (IS("HID_CLEAR")) {
        CHECK(!sdk_hid_clear(s));
    } else if (IS("ASSERT_HID_WATCH")) {
        CHECK(c->inbox[0].id == i);
        take(&c->inbox[0], v);
    } else if (IS("ASSERT_INPUT_STATUS")) {
        CHECK(sdk_input(s, &id, b, i, j, &n) == k);
    } else if (IS("HID_CLOSE")) {
        CHECK(!sdk_hid_close(s));
    } else {
        fprintf(stderr, "Unknown operation %s\n", operation);
        exit(1);
    }
}
int main(int argc, char **argv) {
    if (argc != 3)
        return 1;
    FILE *file = fopen(argv[2], "r");
    if (!file)
        return 1;
    char *line = NULL, *name = NULL;
    size_t capacity = 0;
    int assertions = 0;
    Case c = {0};
    while (getline(&line, &capacity, file) >= 0) {
        char *fields[8] = {0}, *save = NULL;
        int n = 0;
        for (char *word = strtok_r(line, " \r\n", &save); word; word = strtok_r(NULL, " \r\n", &save)) {
            CHECK(n < 7);
            fields[n++] = word;
        }
        operation = fields[0];
        CHECK(n);
        if (IS("CASE")) {
            CHECK(!name && n == 3);
            name = strdup(fields[1]);
            current_case = name;
            assertions = 0;
            memset(&c, 0, sizeof(c));
            atomic_init(&c.net_count, 0);
            atomic_init(&c.disconnected, 0);
            c.sdk = sdk_new();
            for (size_t i = 0; i < 8; i++) {
                CHECK(mtx_init(&c.inbox[i].lock, mtx_plain) == thrd_success);
                CHECK(cnd_init(&c.inbox[i].cond) == thrd_success);
            }
        } else if (IS("END_CASE")) {
            CHECK(name);
            if (c.closing)
                thrd_join(c.closer, NULL);
            contract_join(c.peer);
            sdk_free(c.sdk);
            contract_free(c.peer);
            for (size_t i = 0; i < 8; i++) {
                cnd_destroy(&c.inbox[i].cond);
                mtx_destroy(&c.inbox[i].lock);
            }
            printf("CONTRACT_PASS %s %s %d\n", argv[1], name, assertions);
            free(name);
            name = NULL;
            current_case = NULL;
        } else {
            CHECK(name);
            double started = now();
            execute(&c, fields);
            c.elapsed = now() - started;
            if (!strncmp(operation, "ASSERT_", 7))
                assertions++;
        }
    }
    int failed = name != NULL || ferror(file);
    free(line);
    fclose(file);
    return failed;
}
