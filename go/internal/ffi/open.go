package ffi

/*
#include "bridge.h"
*/
import "C"
import (
	"runtime/cgo"
	"strings"
	"unsafe"

	"github.com/fewensa/allblue/go/classic"
	"github.com/fewensa/allblue/go/internal/model"
	"github.com/fewensa/allblue/go/serial"
	"github.com/fewensa/allblue/go/usb"
)

type stringsArg struct {
	alloc []*C.char
	err   error
}

func (s *stringsArg) get(v string) *C.char {
	if v == "" {
		return nil
	}
	if strings.IndexByte(v, 0) >= 0 {
		s.err = model.ErrInvalidArg
		return nil
	}
	p := C.CString(v)
	s.alloc = append(s.alloc, p)
	return p
}

func (s *stringsArg) free() {
	for _, p := range s.alloc {
		C.free(unsafe.Pointer(p))
	}
}

func fd(v *int32) C.int32_t {
	if v == nil {
		return -1
	}
	return C.int32_t(*v)
}

func Open(ep model.Endpoint, timeout uint32, control *OpenControl, interactive bool) (*Channel, error) {
	var raw *C.allblue_channel_t
	flow, err := withEndpoint(ep, timeout, func(kind int, typed unsafe.Pointer) C.allblue_status_t {
		return control.open(kind, typed, interactive, &raw)
	})
	if err != nil {
		if flow != 0 {
			flow.Delete()
		}
		return nil, err
	}
	return &Channel{ptr: raw, flow: flow}, nil
}

type nativeEndpointCall func(kind int, typed unsafe.Pointer) C.allblue_status_t

func withEndpoint(ep model.Endpoint, timeout uint32, apply nativeEndpointCall) (cgo.Handle, error) {
	var s stringsArg
	defer s.free()
	var flowHandle cgo.Handle
	var run func() C.allblue_status_t
	switch e := ep.(type) {
	case model.TcpEndpoint, model.UdpEndpoint:
		return 0, withNetEndpoint(ep, timeout, apply)
	case model.BleEndpoint:
		o := C.allblue_ble_open_opts_t{
			struct_size:             C.sizeof_allblue_ble_open_opts_t,
			device_id:               s.get(e.DeviceID),
			profile:                 C.int32_t(e.Profile),
			service_uuid:            s.get(e.ServiceUUID),
			write_uuid:              s.get(e.WriteUUID),
			notify_uuid:             s.get(e.NotifyUUID),
			flow_uuid:               s.get(e.FlowUUID),
			write_with_response:     C.int32_t(e.WriteWithResponse) - 1,
			service_selection_order: C.size_t(e.ServiceSelectionOrder),
			write_mode:              C.int32_t(e.WriteMode),
			override_chunk_size:     C.size_t(e.OverrideChunkSize),
			ring_capacity:           C.size_t(e.RingCapacity),
			connect_timeout_ms:      C.uint32_t(timeout),
		}
		if err := bleOptions(&o, e, &s); err != nil {
			return 0, err
		}
		defer C.free(unsafe.Pointer(o.profile_candidates))
		if f := e.CustomFlow; f != nil {
			if f.ParsePacket == nil {
				return 0, model.ErrInvalidArg
			}
			flowHandle = cgo.NewHandle(f.ParsePacket)
			p := (*C.allblue_custom_flow_t)(C.malloc(C.sizeof_allblue_custom_flow_t))
			defer C.free(unsafe.Pointer(p))
			*p = C.flow_config(C.uint32_t(f.InitialCredits), C.uint32_t(f.InitialMTU), C.uintptr_t(flowHandle))
			o.custom_flow = p
		}
		run = func() C.allblue_status_t { return apply(1, unsafe.Pointer(&o)) }
	case classic.Endpoint:
		if e.RFCOMMChannel > 30 {
			return 0, model.ErrInvalidArg
		}
		capacity := e.ReadBufferCapacity
		if capacity == 0 {
			capacity = e.RingCapacity
		}
		o := C.allblue_classic_open_opts_t{
			struct_size:        C.sizeof_allblue_classic_open_opts_t,
			device_id:          s.get(e.DeviceID),
			spp_uuid:           s.get(e.SPPUUID),
			rfcomm_channel:     C.uint8_t(e.RFCOMMChannel),
			overflow_policy:    C.size_t(e.OverflowPolicy),
			mfi_protocol:       s.get(e.MFiProtocol),
			connect_timeout_ms: C.uint32_t(timeout),
			ring_capacity:      C.size_t(capacity),
		}
		if e.Secure {
			o.secure = 1
		}
		run = func() C.allblue_status_t { return apply(2, unsafe.Pointer(&o)) }
	case usb.Endpoint:
		o := C.allblue_usb_open_opts_t{
			struct_size:           C.sizeof_allblue_usb_open_opts_t,
			device_id:             s.get(e.DeviceID),
			vid:                   C.uint16_t(e.VID),
			pid:                   C.uint16_t(e.PID),
			serial_number:         s.get(e.SerialNumber),
			interface_number:      C.int32_t(e.InterfaceNumber),
			in_endpoint:           C.int32_t(e.InEndpoint),
			out_endpoint:          C.int32_t(e.OutEndpoint),
			backend:               C.int32_t(e.Backend),
			android_fd:            fd(e.AndroidFD),
			zero_length_in_policy: C.size_t(e.ZeroLengthInPolicy),
			open_timeout_ms:       C.uint32_t(timeout),
			ring_capacity:         C.size_t(e.RingCapacity),
		}
		if e.ConfigurationValue != nil {
			o.has_configuration_value = 1
			o.configuration_value = C.uint8_t(*e.ConfigurationValue)
		}
		if e.AlternateSetting != nil {
			o.has_alternate_setting = 1
			o.alternate_setting = C.uint8_t(*e.AlternateSetting)
		}
		if detach := e.DetachKernelDriver; detach != nil {
			o.detach_kernel_driver = -1
			if *detach {
				o.detach_kernel_driver = 1
			}
		}
		if o.in_endpoint == 0 {
			o.in_endpoint = -1
		}
		if o.out_endpoint == 0 {
			o.out_endpoint = -1
		}
		run = func() C.allblue_status_t { return apply(3, unsafe.Pointer(&o)) }
	case serial.Endpoint:
		o := C.allblue_serial_open_opts_t{
			struct_size:   C.sizeof_allblue_serial_open_opts_t,
			path:          s.get(e.Path),
			baud_rate:     C.uint32_t(e.BaudRate),
			data_bits:     C.uint8_t(e.DataBits),
			parity:        C.uint8_t(e.Parity),
			stop_bits:     C.uint8_t(e.StopBits),
			flow_control:  C.uint8_t(e.FlowControl),
			ring_capacity: C.size_t(e.RingCapacity),
			android_fd:    fd(e.AndroidFD),
			vid:           C.uint16_t(e.VID),
			pid:           C.uint16_t(e.PID),
		}
		run = func() C.allblue_status_t { return apply(4, unsafe.Pointer(&o)) }
	default:
		return 0, model.ErrInvalidArg
	}
	err := s.err
	if err == nil {
		err = call(run)
	}
	return flowHandle, err
}
