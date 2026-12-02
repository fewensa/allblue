package main

/*
#cgo LDFLAGS: -lcontract_peer -lcontract_profile
#include "contract_peer.h"
int32_t contract_missing_ff03_mode(void);
static int open_reports(int features, Peer **peer, allblue_hid_device_t **out) {
    *peer = contract_new(0);
    allblue_hid_custom_vtable_t table = contract_hid_table(*peer, features);
    return allblue_hid_open_custom(&table, out);
}
*/
import "C"

import (
	"unsafe"

	ab "github.com/fewensa/allblue/go"
	"github.com/fewensa/allblue/go/hid"
)

type peer struct{ raw *C.Peer }

func (p *peer) open(capacity, mode, mtu int, fallback bool) *ab.ALLBlueChannel {
	if fallback {
		equal(mode, int(ab.WriteIvtFF03))
		mode = int(C.contract_missing_ff03_mode())
	}
	var ch *C.allblue_channel_t
	equal(int(C.allblue_contract_peer_open(C.size_t(capacity), C.int32_t(mode), C.size_t(mtu), &p.raw, &ch)), 0)
	return ab.FromContractHandle(unsafe.Pointer(ch))
}
func (p *peer) openHID(features int) *hid.ALLBlueHidDevice {
	var dev *C.allblue_hid_device_t
	equal(int(C.open_reports(C.int(features), &p.raw, &dev)), 0)
	return hid.FromContractHandle(unsafe.Pointer(dev))
}
func (p *peer) control(op string, args []string) {
	switch op {
	case "PEER_PUSH_RX", "PEER_PUSH_FLOW", "PEER_SCHEDULE_RX", "PEER_SCHEDULE_FLOW", "PEER_FLOW_AFTER_TX", "PEER_INPUT":
		b := payload(args[len(args)-1])
		ptr, n := (*C.uint8_t)(unsafe.Pointer(unsafe.SliceData(b))), C.size_t(len(b))
		switch op {
		case "PEER_PUSH_RX":
			C.allblue_contract_peer_push_rx(p.raw, ptr, n)
		case "PEER_PUSH_FLOW":
			C.allblue_contract_peer_push_flow(p.raw, ptr, n)
		case "PEER_SCHEDULE_RX":
			C.allblue_contract_peer_schedule_rx(p.raw, C.int(number(args[0])), ptr, n)
		case "PEER_SCHEDULE_FLOW":
			C.allblue_contract_peer_schedule_flow(p.raw, C.int(number(args[0])), ptr, n)
		case "PEER_FLOW_AFTER_TX":
			C.contract_flow_after_tx(p.raw, C.int(number(args[0])), ptr, n)
		case "PEER_INPUT":
			C.allblue_contract_hid_peer_push_input(p.raw, C.uint8_t(number(args[0])), ptr, n)
		}
	case "PEER_TX_RULE":
		C.allblue_contract_peer_set_tx_rule(p.raw, C.int(number(args[0])), C.int(number(args[1])), 0)
	case "PEER_READY":
		C.allblue_contract_peer_set_write_ready(p.raw, C.int(number(args[0])))
	case "PEER_SCHEDULE_READY":
		C.allblue_contract_peer_schedule_write_ready(p.raw, C.int(number(args[0])))
	case "SCHEDULE_DISCONNECT":
		C.allblue_contract_peer_schedule_disconnect(p.raw, C.int(number(args[0])))
	default:
		panic("unknown operation: " + op)
	}
}
func (p *peer) packet(hid bool) (int, int, []byte) {
	var buf [4096]C.uint8_t
	var n C.size_t
	var id C.uint8_t
	var status C.int
	if hid {
		status = C.allblue_contract_hid_peer_pop_output(p.raw, &id, &buf[0], C.size_t(len(buf)), &n)
	} else {
		status = C.allblue_contract_peer_pop_tx_packet(p.raw, &buf[0], C.size_t(len(buf)), &n)
	}
	return int(status), int(id), C.GoBytes(unsafe.Pointer(&buf[0]), C.int(n))
}
func (p *peer) join() { C.contract_join(p.raw) }
func (p *peer) free() { C.contract_free(p.raw) }
