package ffi

/*
#include "bridge.h"
*/
import "C"
import (
	"runtime/cgo"
	"unsafe"

	"github.com/fewensa/allblue/go/internal/model"
)

type Device struct {
	ID, Name  string
	Transport model.Transport
	Ble       *model.BleDetail
	Classic   *model.ClassicDetail
	Usb       *model.UsbDetail
	Serial    *model.SerialDetail
	Net       *model.NetDetail
}

func device(p *C.allblue_device_t) Device {
	d := Device{ID: C.GoString(p.id), Name: C.GoString(p.name), Transport: model.Transport(p.transport)}
	switch d.Transport {
	case model.Ble:
		b := &model.BleDetail{
			RSSI:                  int16(p.rssi),
			Connectable:           p.connectable != 0,
			ManufacturerCompanyID: uint16(p.manufacturer_company_id),
			ManufacturerData:      copyBytes((*C.uint8_t)(p.manufacturer_data), p.manufacturer_data_len),
		}
		for _, uuid := range unsafe.Slice(p.service_uuids, int(p.service_uuids_len)) {
			b.ServiceUUIDs = append(b.ServiceUUIDs, C.GoString(uuid))
		}
		copyAdvertisement(p, b)
		d.Ble = b
	case model.Classic:
		d.Classic = &model.ClassicDetail{Paired: p.paired != 0}
	case model.USB:
		d.Usb = &model.UsbDetail{
			DeviceName:      C.GoString(p.path),
			VID:             uint16(p.vid),
			PID:             uint16(p.pid),
			InterfaceNumber: int32(p.interface_number),
			SerialNumber:    C.GoString(p.serial_number),
		}
		if p.path != nil {
			var fields *C.allblue_usb_interface_t
			var count C.size_t
			if C.allblue_device_usb_interfaces(p, &fields, &count) == C.ALLBLUE_OK {
				for _, f := range unsafe.Slice(fields, int(count)) {
					d.Usb.Interfaces = append(d.Usb.Interfaces, model.UsbInterfaceDescriptor{
						Number: uint8(f.number), AlternateSetting: uint8(f.alternate_setting),
						ClassCode: uint8(f.class_code), SubclassCode: uint8(f.subclass_code),
						ProtocolCode: uint8(f.protocol_code), EndpointCount: uint8(f.endpoint_count),
					})
				}
			}
		}
	case model.Serial:
		d.Serial = &model.SerialDetail{Path: C.GoString(p.path)}
	}
	return d
}

func Devices(t model.Transport) ([]Device, error) {
	var p *C.allblue_device_t
	var count C.size_t
	if err := call(func() C.allblue_status_t { return C.allblue_devices(C.int32_t(t), nil, nil, &p, &count) }); err != nil {
		return nil, err
	}
	defer C.allblue_devices_free(p, count)
	result := make([]Device, 0, int(count))
	items := unsafe.Slice(p, int(count))
	for i := range items {
		result = append(result, device(&items[i]))
	}
	return result, nil
}

func Discover(t model.Transport, interactive bool, fn func(Device)) (func(), error) {
	var p *C.allblue_discoverer_t
	h := cgo.NewHandle(fn)
	if err := call(func() C.allblue_status_t { return C.discover(C.int32_t(t), flag(interactive), C.uintptr_t(h), &p) }); err != nil {
		h.Delete()
		return nil, err
	}
	return func() { C.allblue_discover_stop(p); h.Delete() }, nil
}

type classicCallbacks struct {
	emit     func(Device)
	complete func()
}

//export goClassicComplete
func goClassicComplete(h C.uintptr_t) { cgo.Handle(h).Value().(classicCallbacks).complete() }

//export goClassicDevice
func goClassicDevice(p *C.allblue_device_t, h C.uintptr_t) {
	cgo.Handle(h).Value().(classicCallbacks).emit(device(p))
}

func DiscoverClassic(cached bool, emit func(Device), complete func()) (func(), error) {
	var p *C.allblue_discoverer_t
	h := cgo.NewHandle(classicCallbacks{emit, complete})
	if err := call(func() C.allblue_status_t { return C.classic_scan(flag(cached), C.uintptr_t(h), &p) }); err != nil {
		h.Delete()
		return nil, err
	}
	return func() { C.allblue_discover_stop(p); h.Delete() }, nil
}

func SupportedTransportMask() uint32 { return uint32(C.allblue_supported_transports()) }
