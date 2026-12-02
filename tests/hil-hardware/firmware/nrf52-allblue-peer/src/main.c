#include <errno.h>
#include <zephyr/bluetooth/bluetooth.h>
#include <zephyr/kernel.h>
#include <zephyr/logging/log.h>
#include <zephyr/sys/byteorder.h>

#include "peer.h"

LOG_MODULE_REGISTER(peer, LOG_LEVEL_INF);

static struct k_spinlock conn_lock;
static struct bt_conn *active;

static const struct bt_data advertising[] = {
	BT_DATA_BYTES(BT_DATA_FLAGS, BT_LE_AD_GENERAL | BT_LE_AD_NO_BREDR),
#if defined(CONFIG_PEER_IVT)
	BT_DATA_BYTES(BT_DATA_UUID16_ALL, BT_BYTES_LIST_LE16(0xff00)),
#elif defined(CONFIG_PEER_FSC)
	BT_DATA_BYTES(BT_DATA_UUID16_SOME, BT_BYTES_LIST_LE16(0xfff0)),
#elif defined(CONFIG_PEER_CUSTOM_ADVERTISE_UUID)
	BT_DATA_BYTES(BT_DATA_UUID128_ALL, PEER_CUSTOM_SERVICE),
#endif
};

static const struct bt_data scan_response[] = {
	BT_DATA(BT_DATA_NAME_COMPLETE, CONFIG_BT_DEVICE_NAME, sizeof(CONFIG_BT_DEVICE_NAME) - 1),
};

struct bt_conn *peer_connection(void)
{
	k_spinlock_key_t key = k_spin_lock(&conn_lock);
	struct bt_conn *conn = active ? bt_conn_ref(active) : NULL;

	k_spin_unlock(&conn_lock, key);
	return conn;
}

static void advertise(struct k_work *work);
static K_WORK_DELAYABLE_DEFINE(advertising_work, advertise);

static void advertise(struct k_work *work)
{
	int err = bt_le_adv_start(
		BT_LE_ADV_PARAM(BT_LE_ADV_OPT_CONN, BT_GAP_ADV_FAST_INT_MIN_2,
				BT_GAP_ADV_FAST_INT_MAX_2, NULL),
		advertising, ARRAY_SIZE(advertising), scan_response, ARRAY_SIZE(scan_response));

	if (err == -ENOMEM || err == -EAGAIN) {
		k_work_reschedule(&advertising_work, K_MSEC(100));
	} else if (err) {
		LOG_ERR("Cannot advertise (%d)", err);
	}
}

static void connected(struct bt_conn *conn, uint8_t err)
{
	if (err) {
		LOG_WRN("Connection failed (0x%02x)", err);
		k_work_reschedule(&advertising_work, K_MSEC(100));
		return;
	}

	peer_profiles_connected();
	k_spinlock_key_t key = k_spin_lock(&conn_lock);

	active = bt_conn_ref(conn);
	k_spin_unlock(&conn_lock, key);
	LOG_INF("Connected");
}

static void disconnected(struct bt_conn *conn, uint8_t reason)
{
	k_spinlock_key_t key = k_spin_lock(&conn_lock);
	struct bt_conn *previous = active;

	active = NULL;
	k_spin_unlock(&conn_lock, key);
	if (previous) {
		bt_conn_unref(previous);
	}

	LOG_INF("Disconnected (0x%02x)", reason);
	k_work_reschedule(&advertising_work, K_NO_WAIT);
}

BT_CONN_CB_DEFINE(connection_callbacks) = {
	.connected = connected,
	.disconnected = disconnected,
};

int main(void)
{
	int err = bt_enable(NULL);

	if (err) {
		LOG_ERR("Bluetooth initialization failed (%d)", err);
		return err;
	}
	peer_profiles_init();
	k_work_schedule(&advertising_work, K_NO_WAIT);
	return 0;
}
