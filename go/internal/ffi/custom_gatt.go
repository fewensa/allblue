package ffi

/*
#include "bridge.h"
*/
import "C"

import (
	"strings"
	"time"
	"unsafe"

	"github.com/fewensa/allblue/go/internal/model"
)

//export goDriverProfile
func goDriverProfile(token C.uintptr_t, out *C.allblue_ble_profile_info_t) C.allblue_status_t {
	return driverStatus(func() error {
		profile, err := attachFrom(token).gatt.ProfileInfo()
		if err != nil {
			return err
		}
		fields := []struct {
			target []C.char
			text   string
		}{
			{out.service_uuid[:], profile.ServiceUUID}, {out.write_uuid[:], profile.WriteUUID},
			{out.notify_uuid[:], profile.NotifyUUID}, {out.flow_uuid[:], profile.FlowUUID},
		}
		for _, field := range fields {
			if len(field.text) >= len(field.target) || strings.ContainsRune(field.text, 0) {
				return model.ErrInvalidArg
			}
			copy(unsafe.Slice((*byte)(unsafe.Pointer(&field.target[0])), len(field.target)), field.text)
		}
		out.write_with_response = C.int32_t(flag(profile.WriteWithResponse))
		out.write_mode = C.int32_t(profile.WriteMode)
		return nil
	})
}

//export goDriverRead
func goDriverRead(token C.uintptr_t, service, characteristic *C.char, timeout C.uint32_t,
	data *C.uint8_t, capacity C.size_t, length *C.size_t) C.allblue_status_t {
	return driverStatus(func() error {
		value, err := attachFrom(token).gatt.ReadCharacteristic(C.GoString(characteristic), C.GoString(service),
			time.Duration(timeout)*time.Millisecond)
		if err != nil {
			return err
		}
		if len(value) > int(capacity) {
			return model.ErrPacketTooBig
		}
		copy(unsafe.Slice((*byte)(unsafe.Pointer(data)), int(capacity)), value)
		*length = C.size_t(len(value))
		return nil
	})
}

//export goDriverMtu
func goDriverMtu(token C.uintptr_t, peer C.uint32_t, out *C.allblue_ble_mtu_t) C.allblue_status_t {
	return driverStatus(func() error {
		var limit *uint32
		if peer != 0 {
			value := uint32(peer)
			limit = &value
		}
		mtu, err := attachFrom(token).gatt.MTU(limit)
		if err != nil {
			return err
		}
		for _, field := range []struct {
			target *C.uint32_t
			value  *uint32
		}{
			{&out.att_mtu, mtu.ATTMTU}, {&out.max_write_payload, mtu.MaxWritePayload}, {&out.peer_limit, mtu.PeerLimit},
		} {
			if field.value != nil {
				*field.target = C.uint32_t(*field.value)
			}
		}
		out.effective_payload = C.uint32_t(mtu.EffectivePayload)
		return nil
	})
}
