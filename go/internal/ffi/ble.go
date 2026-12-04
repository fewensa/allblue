package ffi

/*
#include <stdlib.h>
#include <allblue/allblue.h>
*/
import "C"
import (
	"github.com/fewensa/allblue/go/internal/model"
	"math"
	"time"
	"unsafe"
)

func bleMilliseconds(d time.Duration) (C.uint32_t, error) {
	if d < 0 || d > time.Duration(math.MaxUint32)*time.Millisecond {
		return 0, model.ErrInvalidArg
	}
	return C.uint32_t((d + time.Millisecond - 1) / time.Millisecond), nil
}

func bleOptions(o *C.allblue_ble_open_opts_t, e model.BleEndpoint, strings *stringsArg) error {
	if e.PreferredMTU != 0 && (e.PreferredMTU < 23 || e.PreferredMTU > 517) {
		return model.ErrInvalidArg
	}
	stall, err := bleMilliseconds(e.WriteStallTimeout)
	if err != nil {
		return err
	}
	delay, err := bleMilliseconds(e.InterChunkDelay)
	if err != nil {
		return err
	}
	o.preferred_mtu = C.uint16_t(e.PreferredMTU)
	o.ivt_fallback_on_credit_timeout = flag(e.IVTFallbackOnCreditTimeout)
	o.write_stall_timeout_ms = stall
	o.inter_chunk_delay_ms = delay
	if len(e.ProfileCandidates) == 0 {
		return nil
	}
	count := C.size_t(len(e.ProfileCandidates))
	array := (*C.allblue_ble_profile_candidate_t)(C.calloc(count, C.sizeof_allblue_ble_profile_candidate_t))
	if array == nil {
		return &model.Error{Code: -10, Message: "Cannot allocate BLE profile candidates"}
	}
	match := func(s model.BleUUIDMatch) C.allblue_ble_uuid_match_t {
		return C.allblue_ble_uuid_match_t{kind: C.int32_t(s.Kind), value: strings.get(s.Value)}
	}
	candidates := unsafe.Slice(array, len(e.ProfileCandidates))
	for i, c := range e.ProfileCandidates {
		candidates[i] = C.allblue_ble_profile_candidate_t{service: match(c.Service), write: match(c.Write), notify: match(c.Notify), flow: match(c.Flow)}
	}
	o.profile_candidates = array
	o.profile_candidate_count = count
	return nil
}

func optionalText(p *C.char) *string {
	if p == nil {
		return nil
	}
	v := C.GoString(p)
	return &v
}

func copyAdvertisement(p *C.allblue_device_t, b *model.BleDetail) {
	var ad C.allblue_ble_advertisement_t
	if C.allblue_device_ble_advertisement(p, &ad) != 0 {
		return
	}
	b.LocalName = optionalText(ad.metadata.local_name)
	b.Address = optionalText(ad.address)
	if ad.metadata.has_tx_power_level != 0 {
		v := int16(ad.metadata.tx_power_level)
		b.TxPowerDBm = &v
	}
	if ad.metadata.service_data_count > 0 {
		b.ServiceData = make(map[string][]byte)
	}
	for i := C.size_t(0); i < ad.metadata.service_data_count; i++ {
		var v C.allblue_ble_service_data_t
		if C.allblue_device_ble_service_data(p, i, &v) == 0 {
			b.ServiceData[C.GoStringN(v.uuid, C.int(v.uuid_len))] = copyBytes(v.data, v.data_len)
		}
	}
	for i := C.size_t(0); i < ad.manufacturer_record_count; i++ {
		var v C.allblue_ble_manufacturer_record_t
		if C.allblue_device_ble_manufacturer_record(p, i, &v) == 0 {
			b.ManufacturerRecords = append(b.ManufacturerRecords, model.BleManufacturerRecord{CompanyID: uint16(v.company_id), Data: copyBytes(v.data, v.data_len)})
		}
	}
}

func (c *Channel) ReadCharacteristic(service, uuid string, ms uint32) ([]byte, error) {
	var args stringsArg
	defer args.free()
	svc, id := args.get(service), args.get(uuid)
	if args.err != nil || id == nil {
		return nil, model.ErrInvalidArg
	}
	data := make([]byte, 512)
	var n C.size_t
	err := call(func() C.allblue_status_t {
		return C.allblue_ble_read_characteristic(c.ptr, svc, id, bytesPtr(data), C.size_t(len(data)), C.uint32_t(ms), &n)
	})
	if err != nil {
		return nil, err
	}
	return data[:int(n)], nil
}

func decodeMTU(v C.allblue_ble_mtu_t) model.BleMTU {
	optional := func(size C.uint32_t) *uint32 {
		if size == 0 {
			return nil
		}
		n := uint32(size)
		return &n
	}
	return model.BleMTU{ATTMTU: optional(v.att_mtu), MaxWritePayload: optional(v.max_write_payload),
		PeerLimit: optional(v.peer_limit), EffectivePayload: uint32(v.effective_payload)}
}
func (c *Channel) MTU() (model.BleMTU, error) {
	var v C.allblue_ble_mtu_t
	err := call(func() C.allblue_status_t { return C.allblue_ble_mtu(c.ptr, &v) })
	return decodeMTU(v), err
}
func (c *Channel) ProfileInfo() (model.BleProfileInfo, error) {
	var v C.allblue_ble_profile_info_t
	err := call(func() C.allblue_status_t { return C.allblue_ble_profile_info(c.ptr, &v) })
	return model.BleProfileInfo{ServiceUUID: C.GoString(&v.service_uuid[0]), WriteUUID: C.GoString(&v.write_uuid[0]),
		NotifyUUID: C.GoString(&v.notify_uuid[0]), FlowUUID: C.GoString(&v.flow_uuid[0]), WriteWithResponse: v.write_with_response != 0, WriteMode: model.WriteMode(v.write_mode)}, err
}
