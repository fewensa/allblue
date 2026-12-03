package ffi

/*
#include <allblue/allblue.h>
*/
import "C"
import (
	"bytes"
	"runtime/cgo"
	"unsafe"

	"github.com/fewensa/allblue/go/internal/model"
)

func copyBytes(p *C.uint8_t, n C.size_t) []byte { return bytes.Clone(unsafe.Slice((*byte)(p), int(n))) }

//export goAllblueData
func goAllblueData(p *C.uint8_t, n C.size_t, token C.uintptr_t) {
	cgo.Handle(token).Value().(func([]byte))(copyBytes(p, n))
}

//export goAllbluePacket
func goAllbluePacket(p *C.allblue_packet_detail_t, token C.uintptr_t) {
	cgo.Handle(token).Value().(func(model.Packet))(model.Packet{
		Kind: model.PacketKind(p.kind), RemoteIP: C.GoString(p.remote_ip), RemotePort: uint16(p.remote_port), Source: C.GoString(p.source),
		Data:               copyBytes(p.data, p.length),
		ServiceUUID:        C.GoString(p.service_uuid),
		CharacteristicUUID: C.GoString(p.characteristic_uuid),
	})
}

//export goAllblueState
func goAllblueState(v C.int32_t, token C.uintptr_t) {
	cgo.Handle(token).Value().(func(model.ConnectionState))(model.ConnectionState(v))
}

//export goAllblueDevice
func goAllblueDevice(p *C.allblue_device_t, token C.uintptr_t) {
	cgo.Handle(token).Value().(func(Device))(device(p))
}

//export goAllblueFlow
func goAllblueFlow(p *C.uint8_t, n C.size_t, credits, mtu *C.int32_t, token C.uintptr_t) {
	d := cgo.Handle(token).Value().(func([]byte) model.FlowDecision)(copyBytes(p, n))
	*credits = C.int32_t(d.CreditDelta)
	*mtu = C.int32_t(d.NewMTU)
}
