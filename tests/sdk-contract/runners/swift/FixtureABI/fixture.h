#pragma once
#include <stddef.h>
#include <stdint.h>
typedef struct allblue_contract_peer Peer;
void *fixture_open(Peer **peer, int cap, int mode, int mtu, int fallback);
void *fixture_hid(Peer **peer, int features);
int fixture_control(Peer *peer, const char *op, int arg, int second, const uint8_t *bytes, size_t n);
void contract_join(Peer *);
void contract_free(Peer *);
