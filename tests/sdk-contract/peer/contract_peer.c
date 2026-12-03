#include "contract_peer.h"
#include <stdlib.h>
#include <string.h>
#include <threads.h>
#include <time.h>

typedef struct Packet {
    struct Packet *next;
    uint8_t id;
    size_t len;
    uint8_t bytes[];
} Packet;

typedef struct Task {
    struct Task *next;
    thrd_t thread;
    Peer *peer;
    int delay;
    enum { RX, FLOW, READY, DISCONNECT, INPUT } op;
    Packet *packet;
} Task;

struct allblue_contract_peer {
    mtx_t lock;
    allblue_custom_sink_t *sink;
    allblue_hid_input_sink_t *hid;
    Packet *head, *tail, *slots[256], *feedback;
    int feedback_call;
    Task *tasks;
    size_t mtu;
    int ready, calls, fail_call, status, hid_status;
    unsigned mask;
};

static Packet *packet(uint8_t id, const uint8_t *bytes, size_t len) {
    if (len > SIZE_MAX - sizeof(Packet)) abort();
    Packet *p = malloc(sizeof(*p) + len);
    if (!p) abort();
    p->id = id;
    p->next = NULL;
    p->len = len;
    if (len) memcpy(p->bytes, bytes, len);
    return p;
}

Peer *contract_new(size_t mtu) {
    Peer *p = calloc(1, sizeof(*p));
    if (!p || mtx_init(&p->lock, mtx_plain) != thrd_success) abort();
    p->mtu = mtu;
    p->ready = 1;
    return p;
}

static void bind(void *ctx, allblue_custom_sink_t *s) { ((Peer *)ctx)->sink = s; }
static void hid_bind(void *ctx, allblue_hid_input_sink_t *s) { ((Peer *)ctx)->hid = s; }
static size_t mtu(void *ctx) {
    Peer *p = ctx;
    mtx_lock(&p->lock);
    size_t n = p->mtu;
    mtx_unlock(&p->lock);
    return n;
}
static uint8_t ready(void *ctx) {
    Peer *p = ctx;
    mtx_lock(&p->lock);
    int r = p->ready;
    mtx_unlock(&p->lock);
    return (uint8_t)r;
}
static void enqueue(Peer *p, Packet *item) {
    if (p->tail) p->tail->next = item;
    else p->head = item;
    p->tail = item;
}
static allblue_status_t write_packet(void *ctx, const uint8_t *data, size_t n, size_t *written) {
    Peer *p = ctx;
    mtx_lock(&p->lock);
    int status = ++p->calls == p->fail_call ? p->status : 0;
    if (!status) { enqueue(p, packet(0, data, n)); *written = n; }
    Packet *feedback = NULL;
    if (!status && p->calls == p->feedback_call) {
        feedback = p->feedback;
        p->feedback = NULL;
    }
    mtx_unlock(&p->lock);
    if (feedback) {
        allblue_contract_peer_push_flow(p, feedback->bytes, feedback->len);
        free(feedback);
    }
    return (allblue_status_t)status;
}
allblue_custom_driver_vtable_t contract_table(Peer *p) {
    return (allblue_custom_driver_vtable_t){sizeof(allblue_custom_driver_vtable_t), p, bind,
                                            mtu, ready, write_packet, NULL, NULL};
}
int allblue_contract_peer_open(size_t cap, int32_t mode, size_t max_pkt, Peer **out, allblue_channel_t **ch) {
    Peer *p = contract_new(max_pkt);
    allblue_custom_driver_vtable_t table = contract_table(p);
    int status = allblue_open_custom(&table, cap, mode, ch);
    if (status) contract_free(p);
    *out = status ? NULL : p;
    return status;
}
void contract_flow_after_tx(Peer *p, int call, const uint8_t *b, size_t n) {
    mtx_lock(&p->lock);
    free(p->feedback);
    p->feedback = packet(0,b,n);
    p->feedback_call = call;
    mtx_unlock(&p->lock);
}
void allblue_contract_peer_set_tx_rule(Peer *p, int call, int status, size_t max_pkt) {
    mtx_lock(&p->lock);
    p->fail_call = call;
    p->status = status;
    if (max_pkt) p->mtu = max_pkt;
    mtx_unlock(&p->lock);
}
void allblue_contract_peer_set_write_ready(Peer *p, int r) {
    mtx_lock(&p->lock);
    p->ready = r;
    mtx_unlock(&p->lock);
    if (r) allblue_custom_sink_notify_write_ready(p->sink);
}
void allblue_contract_peer_push_rx(Peer *p, const uint8_t *b, size_t n) {
    allblue_custom_sink_push_data(p->sink, b, n);
}
void allblue_contract_peer_push_flow(Peer *p, const uint8_t *b, size_t n) {
    allblue_custom_sink_push_flow_control(p->sink, b, n);
}
void allblue_contract_hid_peer_push_input(Peer *p, uint8_t id, const uint8_t *b, size_t n) {
    if (allblue_hid_input_sink_push(p->hid, id, b, n)) abort();
}
int allblue_contract_hid_peer_pop_output(Peer *p, uint8_t *id, uint8_t *b, size_t cap, size_t *len) {
    mtx_lock(&p->lock);
    Packet *item = p->head;
    int status = !item ? -4 : item->len > cap ? -6 : 0;
    if (!status) {
        *id = item->id;
        *len = item->len;
        if (*len) memcpy(b, item->bytes, *len);
        p->head = item->next;
        if (!p->head) p->tail = NULL;
        free(item);
    }
    mtx_unlock(&p->lock);
    return status;
}
int allblue_contract_peer_pop_tx_packet(Peer *p, uint8_t *b, size_t cap, size_t *len) {
    uint8_t ignored;
    return allblue_contract_hid_peer_pop_output(p, &ignored, b, cap, len);
}
void allblue_contract_hid_peer_set_status_rule(Peer *p, unsigned mask, int status) {
    mtx_lock(&p->lock);
    p->mask = mask;
    p->hid_status = status;
    mtx_unlock(&p->lock);
}
static int hid_output(void *ctx, uint8_t id, const uint8_t *b, size_t n, size_t *written) {
    Peer *p = ctx;
    mtx_lock(&p->lock);
    int status = p->mask & CONTRACT_OUTPUT ? p->hid_status : 0;
    if (!status) { enqueue(p, packet(id, b, n)); *written = n; }
    mtx_unlock(&p->lock);
    return status;
}
static void slot(Peer *p, uint8_t id, const uint8_t *b, size_t n) {
    free(p->slots[id]);
    p->slots[id] = packet(id, b, n);
}
void allblue_contract_hid_peer_set_feature_slot(Peer *p, uint8_t id, const uint8_t *b, size_t n) {
    mtx_lock(&p->lock);
    slot(p, id, b, n);
    mtx_unlock(&p->lock);
}
static int send_feature(void *ctx, uint8_t id, const uint8_t *b, size_t n) {
    Peer *p = ctx;
    mtx_lock(&p->lock);
    int status = p->mask & CONTRACT_SEND_FEATURE ? p->hid_status : 0;
    if (!status) slot(p, id, b, n);
    mtx_unlock(&p->lock);
    return status;
}
static int get_feature(void *ctx, uint8_t id, uint8_t *b, size_t cap, size_t *len) {
    Peer *p = ctx;
    mtx_lock(&p->lock);
    Packet *item = p->slots[id];
    int status = p->mask & CONTRACT_GET_FEATURE ? p->hid_status : 0;
    if (!status && item && item->len > cap) status = -6;
    if (!status) {
        *len = item ? item->len : 0;
        if (*len) memcpy(b, item->bytes, *len);
    }
    mtx_unlock(&p->lock);
    return status;
}
allblue_hid_custom_vtable_t contract_hid_table(Peer *p, int features) {
    return (allblue_hid_custom_vtable_t){sizeof(allblue_hid_custom_vtable_t), p, hid_bind,
             hid_output, features ? send_feature : NULL, features ? get_feature : NULL, NULL};
}
int allblue_contract_hid_peer_open(Peer **out, allblue_hid_device_t **dev) {
    Peer *p = contract_new(0);
    allblue_hid_custom_vtable_t table = contract_hid_table(p, 1);
    int status = allblue_hid_open_custom(&table, dev);
    if (status) contract_free(p);
    *out = status ? NULL : p;
    return status;
}

static int deliver(void *ctx) {
    Task *task = ctx;
    struct timespec delay = {task->delay / 1000, (task->delay % 1000) * 1000000L};
    while (thrd_sleep(&delay, &delay) == -1) {}
    Peer *p = task->peer;
    Packet *item = task->packet;
    switch (task->op) {
    case RX: allblue_contract_peer_push_rx(p, item->bytes, item->len); break;
    case FLOW: allblue_contract_peer_push_flow(p, item->bytes, item->len); break;
    case READY: allblue_contract_peer_set_write_ready(p, 1); break;
    case DISCONNECT: allblue_custom_sink_notify_state(p->sink, ALLBLUE_STATE_DISCONNECTED); break;
    case INPUT: allblue_contract_hid_peer_push_input(p, item->id, item->bytes, item->len); break;
    }
    return 0;
}
static void schedule(Peer *p, int delay, int op, uint8_t id, const uint8_t *b, size_t n) {
    Task *task = calloc(1, sizeof(*task));
    if (!task) abort();
    task->peer = p;
    task->delay = delay;
    task->op = op;
    task->packet = packet(id, b, n);
    mtx_lock(&p->lock);
    task->next = p->tasks;
    p->tasks = task;
    if (thrd_create(&task->thread, deliver, task) != thrd_success) abort();
    mtx_unlock(&p->lock);
}
void allblue_contract_peer_schedule_rx(Peer *p, int ms, const uint8_t *b, size_t n) {
    schedule(p, ms, RX, 0, b, n);
}
void allblue_contract_peer_schedule_flow(Peer *p, int ms, const uint8_t *b, size_t n) {
    schedule(p, ms, FLOW, 0, b, n);
}
void allblue_contract_peer_schedule_write_ready(Peer *p, int ms) { schedule(p, ms, READY, 0, NULL, 0); }
void allblue_contract_peer_schedule_disconnect(Peer *p, int ms) { schedule(p, ms, DISCONNECT, 0, NULL, 0); }
void allblue_contract_hid_peer_schedule_input(Peer *p, int ms, uint8_t id, const uint8_t *b, size_t n) {
    schedule(p, ms, INPUT, id, b, n);
}
void contract_join(Peer *p) {
    if (!p) return;
    mtx_lock(&p->lock);
    Task *task = p->tasks;
    p->tasks = NULL;
    mtx_unlock(&p->lock);
    while (task) {
        Task *next = task->next;
        thrd_join(task->thread, NULL);
        free(task->packet);
        free(task);
        task = next;
    }
}
void contract_free(Peer *p) {
    if (!p) return;
    contract_join(p);
    if (p->sink) allblue_custom_sink_free(p->sink);
    if (p->hid) allblue_hid_input_sink_free(p->hid);
    while (p->head) { Packet *next = p->head->next; free(p->head); p->head = next; }
    for (size_t i = 0; i < 256; ++i) free(p->slots[i]);
    free(p->feedback);
    mtx_destroy(&p->lock);
    free(p);
}
