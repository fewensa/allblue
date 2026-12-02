"""Peer controls bound with the same CFFI types as the two public SDKs."""
import os
import sys
from pathlib import Path

from allblue._cdefs import ffi
from allblue.channel import Channel
from allblue_hid._cdefs import ffi as hid_ffi
from allblue_hid._loader import native as hid_native
from allblue_hid.device import ALLBlueHidDevice


LIB = Path(os.environ["ALLBLUE_LIB_DIR"])
SUFFIX = ".dylib" if sys.platform == "darwin" else ".so"
COMMON = """
typedef struct allblue_contract_peer Peer;
void contract_join(Peer *);
void contract_free(Peer *);
"""
ffi.cdef(COMMON + """
int allblue_contract_peer_open(size_t, int32_t, size_t, Peer **, allblue_channel_t **);
void allblue_contract_peer_push_rx(Peer *, const uint8_t *, size_t);
void allblue_contract_peer_push_flow(Peer *, const uint8_t *, size_t);
void allblue_contract_peer_schedule_rx(Peer *, int, const uint8_t *, size_t);
void allblue_contract_peer_schedule_flow(Peer *, int, const uint8_t *, size_t);
void contract_flow_after_tx(Peer *, int, const uint8_t *, size_t);
void allblue_contract_peer_set_write_ready(Peer *, int);
void allblue_contract_peer_schedule_write_ready(Peer *, int);
void allblue_contract_peer_schedule_disconnect(Peer *, int);
void allblue_contract_peer_set_tx_rule(Peer *, int, int, size_t);
int allblue_contract_peer_pop_tx_packet(Peer *, uint8_t *, size_t, size_t *);
int32_t contract_missing_ff03_mode(void);
""")
hid_ffi.cdef(COMMON + """
Peer *contract_new(size_t);
allblue_hid_custom_vtable_t contract_hid_table(Peer *, int);
void allblue_contract_hid_peer_push_input(Peer *, uint8_t, const uint8_t *, size_t);
int allblue_contract_hid_peer_pop_output(Peer *, uint8_t *, uint8_t *, size_t, size_t *);
""")
peer = ffi.dlopen(str(LIB / ("libcontract_peer" + SUFFIX)))
hid_peer = hid_ffi.dlopen(str(LIB / ("libcontract_peer" + SUFFIX)))
profile = ffi.dlopen(str(LIB / ("libcontract_profile" + SUFFIX)))


def open_channel(cap, mode, mtu):
    p, ch = ffi.new("Peer **"), ffi.new("allblue_channel_t **")
    if peer.allblue_contract_peer_open(cap, mode, mtu, p, ch):
        raise RuntimeError("open_channel")
    return p[0], Channel(ch[0])


def open_hid(features):
    p = hid_peer.contract_new(0)
    table = hid_ffi.new("allblue_hid_custom_vtable_t *", hid_peer.contract_hid_table(p, features))
    dev = hid_ffi.new("allblue_hid_device_t **")
    if hid_native().allblue_hid_open_custom(table, dev):
        hid_peer.contract_free(p)
        raise RuntimeError("open_hid")
    return p, ALLBlueHidDevice(dev[0])


def packet(p):
    data, size = ffi.new("uint8_t[4096]"), ffi.new("size_t *")
    status = peer.allblue_contract_peer_pop_tx_packet(p, data, len(data), size)
    return status, ffi.buffer(data, size[0])[:]


def output(p):
    data, size = hid_ffi.new("uint8_t[4096]"), hid_ffi.new("size_t *")
    report = hid_ffi.new("uint8_t *")
    if hid_peer.allblue_contract_hid_peer_pop_output(p, report, data, len(data), size):
        raise RuntimeError("missing output report")
    return report[0], hid_ffi.buffer(data, size[0])[:]
