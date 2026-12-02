#ifndef ALLBLUE_HIL_PEER_H_
#define ALLBLUE_HIL_PEER_H_

#include <zephyr/bluetooth/conn.h>
#include <zephyr/bluetooth/uuid.h>

#define PEER_CUSTOM_SERVICE BT_UUID_128_ENCODE(0xab001360, 0x4821, 0x4ab6, 0x9438, 0x000000000001ULL)
#define PEER_CUSTOM_WRITE BT_UUID_128_ENCODE(0xab001360, 0x4821, 0x4ab6, 0x9438, 0x000000000002ULL)
#define PEER_CUSTOM_NOTIFY BT_UUID_128_ENCODE(0xab001360, 0x4821, 0x4ab6, 0x9438, 0x000000000003ULL)
#define PEER_CUSTOM_READ BT_UUID_128_ENCODE(0xab001360, 0x4821, 0x4ab6, 0x9438, 0x000000000004ULL)

struct bt_conn *peer_connection(void);
void peer_profiles_init(void);
void peer_profiles_connected(void);

#endif
