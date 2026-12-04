#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <zephyr/bluetooth/att.h>
#include <zephyr/bluetooth/gatt.h>
#include <zephyr/kernel.h>
#include <zephyr/logging/log.h>
#include <zephyr/shell/shell.h>
#include <zephyr/sys/atomic.h>
#include <zephyr/sys/byteorder.h>

#include "peer.h"

LOG_MODULE_DECLARE(peer);

#define WRITE_BOTH (BT_GATT_CHRC_WRITE | BT_GATT_CHRC_WRITE_WITHOUT_RESP)
#define ECHO_MAX 512
#define IVT_INITIAL_CREDITS 8

struct echo_target {
	const struct bt_gatt_attr *notify;
};

struct echo_packet {
	struct bt_conn *conn;
	const struct bt_gatt_attr *notify;
	uint16_t length;
	uint8_t bytes[ECHO_MAX];
};

K_MSGQ_DEFINE(echo_queue, sizeof(struct echo_packet), 48, 4);

static atomic_t echoed_bytes;
static atomic_t sink_bytes;
static atomic_t rejected_writes;

static ssize_t echo_write(struct bt_conn *conn, const struct bt_gatt_attr *attr,
			  const void *buf, uint16_t len, uint16_t offset, uint8_t flags)
{
	const struct echo_target *target = attr->user_data;
	const struct bt_gatt_attr *notify = target ? target->notify : attr;
	struct echo_packet packet = {.notify = notify, .length = len};

	if (offset || (flags & BT_GATT_WRITE_FLAG_PREPARE)) {
		return BT_GATT_ERR(BT_ATT_ERR_INVALID_OFFSET);
	}
	if (len > sizeof(packet.bytes)) {
		return BT_GATT_ERR(BT_ATT_ERR_INVALID_ATTRIBUTE_LEN);
	}
	if (!bt_gatt_is_subscribed(conn, notify, BT_GATT_CCC_NOTIFY)) {
		return BT_GATT_ERR(BT_ATT_ERR_CCC_IMPROPER_CONF);
	}
	packet.conn = bt_conn_ref(conn);
	memcpy(packet.bytes, buf, len);
	if (k_msgq_put(&echo_queue, &packet, K_NO_WAIT)) {
		bt_conn_unref(packet.conn);
		atomic_inc(&rejected_writes);
		return BT_GATT_ERR(BT_ATT_ERR_INSUFFICIENT_RESOURCES);
	}
	return len;
}

#if defined(CONFIG_PEER_IVT)
static struct echo_target ivt_target;
static atomic_t starving;
static atomic_t limit;
static atomic_t mtu_dirty;
static atomic_t credits;
static atomic_t flow_subscribed;
static atomic_t ordered;
static atomic_t bad_ccc_order;

#if defined(CONFIG_PEER_NATIVE_TIMING)
static atomic_t timing_reads;

static ssize_t timing_write(struct bt_conn *conn, const struct bt_gatt_attr *attr,
			    const void *buf, uint16_t len, uint16_t offset, uint8_t flags)
{
	if (flags == 0 && offset == 0 && len >= 5 && !memcmp(buf, "ABH-A", 5)) {
		LOG_INF("ABH-A received");
		k_sleep(K_MSEC(1200));
		LOG_INF("ABH-A responding");
	}
	if (flags == 0 && offset == 0 && len == 5 && !memcmp(buf, "ABH-E", 5)) {
		LOG_INF("ABH-E received");
		k_sleep(K_MSEC(60));
		return BT_GATT_ERR(BT_ATT_ERR_WRITE_NOT_PERMITTED);
	}
	return echo_write(conn, attr, buf, len, offset, flags);
}

static ssize_t timing_read(struct bt_conn *conn, const struct bt_gatt_attr *attr,
			   void *buf, uint16_t len, uint16_t offset)
{
	atomic_val_t attempt = atomic_inc(&timing_reads);
	uint8_t note[] = {'N', (attempt == 0 ? '1' : '2' + attempt)};
	uint8_t reply[] = {'R', '1' + attempt};
	int err = bt_gatt_notify(conn, attr, note, sizeof(note));

	LOG_INF("Read %c received, notify result %d", reply[1], err);
	k_sleep(K_MSEC(attempt == 0 ? 150 : 1100));
	LOG_INF("Read %c responding", reply[1]);
	return bt_gatt_attr_read(conn, attr, buf, len, offset, reply, sizeof(reply));
}

static ssize_t timing_sink(struct bt_conn *conn, const struct bt_gatt_attr *attr,
			   const void *buf, uint16_t len, uint16_t offset, uint8_t flags)
{
	atomic_add(&sink_bytes, len);
	return len;
}

#define IVT_WRITE timing_write
#define IVT_NOTIFY_PROPS (BT_GATT_CHRC_NOTIFY | BT_GATT_CHRC_READ)
#define IVT_NOTIFY_PERMS BT_GATT_PERM_READ
#define IVT_READ timing_read
#define IVT_TIMING_SINK BT_GATT_CHARACTERISTIC(BT_UUID_DECLARE_16(0xff04), \
	BT_GATT_CHRC_WRITE_WITHOUT_RESP, BT_GATT_PERM_WRITE, NULL, timing_sink, NULL)
#else
#define IVT_WRITE echo_write
#define IVT_NOTIFY_PROPS BT_GATT_CHRC_NOTIFY
#define IVT_NOTIFY_PERMS BT_GATT_PERM_NONE
#define IVT_READ NULL
#define IVT_TIMING_SINK
#endif

static void flow_ccc(const struct bt_gatt_attr *attr, uint16_t value)
{
	atomic_set(&flow_subscribed, value == BT_GATT_CCC_NOTIFY);
}

static void echo_ccc(const struct bt_gatt_attr *attr, uint16_t value)
{
	if (value != BT_GATT_CCC_NOTIFY) {
		atomic_clear(&ordered);
		atomic_clear(&credits);
		return;
	}
	if (!atomic_get(&flow_subscribed)) {
		atomic_inc(&bad_ccc_order);
		return;
	}
	atomic_set(&credits, IVT_INITIAL_CREDITS);
	atomic_set(&mtu_dirty, 1);
	atomic_set(&ordered, 1);
}

BT_GATT_SERVICE_DEFINE(ivt,
	BT_GATT_PRIMARY_SERVICE(BT_UUID_DECLARE_16(0xff00)),
	BT_GATT_CHARACTERISTIC(BT_UUID_DECLARE_16(0xff02), WRITE_BOTH,
			       BT_GATT_PERM_WRITE, NULL, IVT_WRITE, &ivt_target),
	BT_GATT_CHARACTERISTIC(BT_UUID_DECLARE_16(0xff01), IVT_NOTIFY_PROPS,
			       IVT_NOTIFY_PERMS, IVT_READ, NULL, NULL),
	BT_GATT_CCC(echo_ccc, BT_GATT_PERM_READ | BT_GATT_PERM_WRITE),
	BT_GATT_CHARACTERISTIC(BT_UUID_DECLARE_16(0xff03), BT_GATT_CHRC_NOTIFY,
			       BT_GATT_PERM_NONE, NULL, NULL, NULL),
	BT_GATT_CCC(flow_ccc, BT_GATT_PERM_READ | BT_GATT_PERM_WRITE),
	IVT_TIMING_SINK
);

enum {
	IVT_NOTIFY_VALUE = 4,
	IVT_FLOW_VALUE = 7,
};

static struct echo_target ivt_target = { .notify = &attr_ivt[IVT_NOTIFY_VALUE] };

static void att_mtu_updated(struct bt_conn *conn, uint16_t tx, uint16_t rx)
{
	atomic_set(&mtu_dirty, 1);
}

static struct bt_gatt_cb gatt_callbacks = {
	.att_mtu_updated = att_mtu_updated,
};

static void send_flow(struct bt_conn *conn)
{
	const struct bt_gatt_attr *flow = &attr_ivt[IVT_FLOW_VALUE];

	if (!atomic_get(&ordered) || !bt_gatt_is_subscribed(conn, flow, BT_GATT_CCC_NOTIFY)) {
		return;
	}

	if (atomic_cas(&mtu_dirty, 1, 0)) {
		uint16_t payload = bt_gatt_get_mtu(conn) - 3;
		atomic_val_t ceiling = atomic_get(&limit);
		uint8_t update[] = {2, 0, 0};

		sys_put_le16(ceiling ? MIN(ceiling, payload) : payload, &update[1]);
		if (bt_gatt_notify(conn, flow, update, sizeof(update))) {
			atomic_set(&mtu_dirty, 1);
			return;
		}
	}

	if (!atomic_get(&starving)) {
		atomic_val_t count = atomic_set(&credits, 0);

		if (count > 0) {
			uint8_t grant[] = {1, MIN(count, UINT8_MAX)};

			if (bt_gatt_notify(conn, flow, grant, sizeof(grant))) {
				atomic_add(&credits, count);
			} else {
				atomic_add(&credits, count - grant[1]);
			}
		}
	}
}
#endif

#if defined(CONFIG_PEER_FSC)
static ssize_t sink_write(struct bt_conn *conn, const struct bt_gatt_attr *attr,
			  const void *buf, uint16_t len, uint16_t offset, uint8_t flags)
{
	if (offset || (flags & BT_GATT_WRITE_FLAG_PREPARE)) {
		return BT_GATT_ERR(BT_ATT_ERR_INVALID_OFFSET);
	}
	atomic_add(&sink_bytes, len);
	return len;
}

static void ignore_ccc(const struct bt_gatt_attr *attr, uint16_t value)
{
}

#if defined(CONFIG_PEER_FSC_COMBINED_ONLY)
#define FSC_PAIR(_rx, _tx, _target)
#else
#define FSC_PAIR(_rx, _tx, _target)						\
	BT_GATT_CHARACTERISTIC(_rx, WRITE_BOTH, BT_GATT_PERM_WRITE,		\
			       NULL, echo_write, &_target),			\
	BT_GATT_CHARACTERISTIC(_tx, BT_GATT_CHRC_NOTIFY, BT_GATT_PERM_NONE,	\
			       NULL, NULL, NULL),				\
	BT_GATT_CCC(ignore_ccc, BT_GATT_PERM_READ | BT_GATT_PERM_WRITE),
static struct echo_target fff0_target;
static struct echo_target fsc_target;
#endif

#define FSC_SINK(_uuid)								\
	BT_GATT_CHARACTERISTIC(_uuid, BT_GATT_CHRC_WRITE, BT_GATT_PERM_WRITE,	\
			       NULL, sink_write, NULL)

#define FSC_COMBINED(_uuid)							\
	BT_GATT_CHARACTERISTIC(_uuid, WRITE_BOTH | BT_GATT_CHRC_NOTIFY,		\
			       BT_GATT_PERM_WRITE, NULL, echo_write, NULL),	\
	BT_GATT_CCC(ignore_ccc, BT_GATT_PERM_READ | BT_GATT_PERM_WRITE)

BT_GATT_SERVICE_DEFINE(fff0,
	BT_GATT_PRIMARY_SERVICE(BT_UUID_DECLARE_16(0xfff0)),
	FSC_PAIR(BT_UUID_DECLARE_16(0xfff1), BT_UUID_DECLARE_16(0xfff2), fff0_target)
	FSC_COMBINED(BT_UUID_DECLARE_16(0xfff4)),
	FSC_SINK(BT_UUID_DECLARE_16(0xfff3))
);

#define FSC_UUID(_a, _b, _c, _d) BT_UUID_DECLARE_128(BT_UUID_128_ENCODE(0x49535343, _a, _b, _c, _d))

BT_GATT_SERVICE_DEFINE(fsc,
	BT_GATT_PRIMARY_SERVICE(FSC_UUID(0xfe7d, 0x4ae5, 0x8fa9, 0x9fafd205e455)),
	FSC_PAIR(FSC_UUID(0x8841, 0x43f4, 0xa8d4, 0xecbe34729bb3),
		 FSC_UUID(0x1e4d, 0x4bd9, 0xba61, 0x23c647249616), fsc_target)
	FSC_COMBINED(FSC_UUID(0xaca3, 0x481c, 0x91ec, 0xd85e28a60318))
);

#if !defined(CONFIG_PEER_FSC_COMBINED_ONLY)
static struct echo_target fff0_target = { .notify = &attr_fff0[4] };
static struct echo_target fsc_target = { .notify = &attr_fsc[4] };
#endif
#endif

#if defined(CONFIG_PEER_CUSTOM)
static struct echo_target custom_target;
static atomic_t already_read;

static ssize_t read_once(struct bt_conn *conn, const struct bt_gatt_attr *attr,
			 void *buf, uint16_t len, uint16_t offset)
{
	static const uint8_t value[] = {0x00, 0x0a, 0x0d, 0x11, 0x13, 0xff};

	if (offset || len < sizeof(value)) {
		return BT_GATT_ERR(BT_ATT_ERR_INVALID_OFFSET);
	}
	if (!atomic_cas(&already_read, 0, 1)) {
		return BT_GATT_ERR(BT_ATT_ERR_READ_NOT_PERMITTED);
	}
	return bt_gatt_attr_read(conn, attr, buf, len, offset, value, sizeof(value));
}

static void custom_ccc(const struct bt_gatt_attr *attr, uint16_t value)
{
}

BT_GATT_SERVICE_DEFINE(custom,
	BT_GATT_PRIMARY_SERVICE(BT_UUID_DECLARE_128(PEER_CUSTOM_SERVICE)),
	BT_GATT_CHARACTERISTIC(BT_UUID_DECLARE_128(PEER_CUSTOM_WRITE), WRITE_BOTH,
			       BT_GATT_PERM_WRITE, NULL, echo_write, &custom_target),
	BT_GATT_CHARACTERISTIC(BT_UUID_DECLARE_128(PEER_CUSTOM_NOTIFY), BT_GATT_CHRC_NOTIFY,
			       BT_GATT_PERM_NONE, NULL, NULL, NULL),
	BT_GATT_CCC(custom_ccc, BT_GATT_PERM_READ | BT_GATT_PERM_WRITE),
	BT_GATT_CHARACTERISTIC(BT_UUID_DECLARE_128(PEER_CUSTOM_READ), BT_GATT_CHRC_READ,
			       BT_GATT_PERM_READ, read_once, NULL, NULL)
);

static struct echo_target custom_target = { .notify = &attr_custom[4] };
#endif

static int notify_echo(const struct echo_packet *packet)
{
	uint16_t offset = 0;

	while (offset < packet->length) {
		uint16_t mtu = bt_gatt_get_mtu(packet->conn);
		uint16_t size = MIN(packet->length - offset, mtu > 3 ? mtu - 3 : 20);
		int err;
		int64_t deadline = k_uptime_get() + 500;

		do {
			err = bt_gatt_notify(packet->conn, packet->notify, &packet->bytes[offset], size);
			if (err != -ENOMEM && err != -ENOBUFS && err != -EAGAIN) {
				break;
			}
			k_sleep(K_MSEC(2));
		} while (k_uptime_get() < deadline);

		if (err) {
			return err;
		}
		offset += size;
	}
	return 0;
}

static void profile_loop(void *a, void *b, void *c)
{
	struct echo_packet packet;

	for (;;) {
		if (!k_msgq_get(&echo_queue, &packet, K_MSEC(5))) {
			int err = notify_echo(&packet);

			if (err) {
				LOG_WRN("Echo notification failed (%d)", err);
			} else {
				atomic_add(&echoed_bytes, packet.length);
#if defined(CONFIG_PEER_IVT)
				atomic_inc(&credits);
#endif
			}
			bt_conn_unref(packet.conn);
		}
#if defined(CONFIG_PEER_IVT)
		struct bt_conn *conn = peer_connection();

		if (conn) {
			send_flow(conn);
			bt_conn_unref(conn);
		}
#endif
	}
}

K_THREAD_DEFINE(profile_thread, 2048, profile_loop, NULL, NULL, NULL, 7, 0, 0);

void peer_profiles_init(void)
{
#if defined(CONFIG_PEER_IVT)
	bt_gatt_cb_register(&gatt_callbacks);
#endif
}

void peer_profiles_connected(void)
{
	atomic_clear(&echoed_bytes);
	atomic_clear(&sink_bytes);
	atomic_clear(&rejected_writes);
#if defined(CONFIG_PEER_IVT)
	atomic_clear(&credits);
	atomic_clear(&flow_subscribed);
	atomic_clear(&ordered);
	atomic_clear(&bad_ccc_order);
#endif
#if defined(CONFIG_PEER_NATIVE_TIMING)
	atomic_clear(&timing_reads);
#endif
#if defined(CONFIG_PEER_CUSTOM)
	atomic_clear(&already_read);
#endif
}

static int peer_stats(const struct shell *shell, size_t argc, char **argv)
{
	shell_print(shell, "echoed=%ld sink=%ld rejected=%ld",
		    (long)atomic_get(&echoed_bytes), (long)atomic_get(&sink_bytes),
		    (long)atomic_get(&rejected_writes));
#if defined(CONFIG_PEER_IVT)
	shell_print(shell, "starvation=%ld mtu_cap=%ld ccc_order_errors=%ld",
		    (long)atomic_get(&starving), (long)atomic_get(&limit),
		    (long)atomic_get(&bad_ccc_order));
#endif
	return 0;
}

#if defined(CONFIG_PEER_IVT)
static int peer_starvation(const struct shell *shell, size_t argc, char **argv)
{
	if (strcmp(argv[1], "0") && strcmp(argv[1], "1")) {
		shell_error(shell, "Use 0 or 1");
		return -EINVAL;
	}
	atomic_set(&starving, argv[1][0] == '1');
	return 0;
}

static int peer_mtu(const struct shell *shell, size_t argc, char **argv)
{
	char *end;
	long value = strtol(argv[1], &end, 10);

	if (*end || end == argv[1] || value < 0 || value > ECHO_MAX) {
		shell_error(shell, "Use a payload cap of 1 through 512, or 0 for automatic");
		return -EINVAL;
	}
	atomic_set(&limit, value);
	atomic_set(&mtu_dirty, 1);
	return 0;
}
#endif

SHELL_STATIC_SUBCMD_SET_CREATE(peer_commands,
	SHELL_CMD_ARG(stats, NULL, "Show connection byte and error counts", peer_stats, 1, 0),
#if defined(CONFIG_PEER_IVT)
	SHELL_CMD_ARG(starvation, NULL, "Set credit starvation (0/1)", peer_starvation, 2, 0),
	SHELL_CMD_ARG(mtu, NULL, "Set IVT payload cap (0 for automatic)", peer_mtu, 2, 0),
#endif
	SHELL_SUBCMD_SET_END
);
SHELL_CMD_REGISTER(peer, &peer_commands, "ALLBlue hardware peer", NULL);
