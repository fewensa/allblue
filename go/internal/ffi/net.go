package ffi

/*
#include "net_bridge.h"
*/
import "C"

import (
	"fmt"
	"github.com/fewensa/allblue/go/internal/model"
	"runtime/cgo"
	"unsafe"
)

// Native arrays may contain C pointers. Keep both the arrays and their pointees
// in C storage until the ABI has copied the caller's options.
type netArgs struct {
	stringsArg
	blocks []unsafe.Pointer
}

func (a *netArgs) free() {
	for _, p := range a.blocks {
		C.free(p)
	}
	a.stringsArg.free()
}

func nativeArray[T any](a *netArgs, n int) []T {
	if n == 0 {
		return nil
	}
	var v T
	p := C.calloc(C.size_t(n), C.size_t(unsafe.Sizeof(v)))
	if p == nil {
		panic("native allocation failed")
	}
	a.blocks = append(a.blocks, p)
	return unsafe.Slice((*T)(p), n)
}

func (a *netArgs) binding(b model.NetworkBinding) *C.allblue_network_binding_t {
	if b == (model.NetworkBinding{}) {
		return nil
	}
	p := &nativeArray[C.allblue_network_binding_t](a, 1)[0]
	*p = C.allblue_network_binding_t{
		interface_name:  a.get(b.InterfaceName),
		interface_index: C.uint32_t(b.InterfaceIndex),
		local_ip:        a.get(b.LocalIP),
		network_handle:  C.uint64_t(b.NetworkHandle),
	}
	return p
}

func (a *netArgs) wifi(e *model.WifiHotspotConfig) *C.allblue_wifi_config_t {
	if e == nil {
		return nil
	}
	if e.Match != model.Exact && e.Match != model.Prefix {
		a.err = model.ErrInvalidArg
		return nil
	}
	p := &nativeArray[C.allblue_wifi_config_t](a, 1)[0]
	*p = a.wifiConfig(*e)
	return p
}

func readBinding(b C.allblue_network_binding_t) model.NetworkBinding {
	return model.NetworkBinding{
		InterfaceName:  C.GoString(b.interface_name),
		InterfaceIndex: uint32(b.interface_index),
		LocalIP:        C.GoString(b.local_ip),
		NetworkHandle:  uint64(b.network_handle),
	}
}

func flag(b bool) C.uint8_t {
	if b {
		return 1
	}
	return 0
}

func openNet(ep model.Endpoint, timeout uint32, control *OpenControl, interactive bool) (*Channel, error) {
	var a netArgs
	defer a.free()
	var ch *C.allblue_channel_t
	var run func() C.allblue_status_t
	switch e := ep.(type) {
	case model.TcpEndpoint:
		if timeout == 0 || (e.ConnectTimeoutMS != 0 && e.ConnectTimeoutMS < timeout) {
			timeout = e.ConnectTimeoutMS
		}
		opts := C.allblue_tcp_endpoint_t{
			struct_size:             C.sizeof_allblue_tcp_endpoint_t,
			host:                    a.get(e.Host),
			port:                    C.uint16_t(e.Port),
			enable_nagle:            flag(e.EnableNagle),
			disable_keepalive:       flag(e.DisableKeepalive),
			connect_timeout_ms:      C.uint32_t(timeout),
			keepalive_idle_secs:     C.uint32_t(e.Keepalive.IdleSeconds),
			keepalive_interval_secs: C.uint32_t(e.Keepalive.IntervalSeconds),
			keepalive_retries:       C.uint32_t(e.Keepalive.Retries),
			recv_buffer_size:        C.size_t(e.RecvBufferSize),
			overflow_policy:         C.size_t(e.OverflowPolicy),
			read_buffer_capacity:    C.size_t(e.ReadBufferCapacity),
			send_buffer_size:        C.size_t(e.SendBufferSize),
			bind:                    a.binding(e.Bind),
			wifi:                    a.wifi(e.WiFi),
		}
		run = func() C.allblue_status_t { return control.open(5, unsafe.Pointer(&opts), interactive, &ch) }
	case model.UdpEndpoint:
		opts := C.allblue_udp_endpoint_t{
			struct_size:       C.sizeof_allblue_udp_endpoint_t,
			remote_host:       a.get(e.RemoteHost),
			remote_port:       C.uint16_t(e.RemotePort),
			local_port:        C.uint16_t(e.LocalPort),
			max_datagram_size: C.uint16_t(e.MaxDatagramSize),
			broadcast:         flag(e.Broadcast),
			multicast_group:   a.get(e.MulticastGroup),
			bind:              a.binding(e.Bind),
			wifi:              a.wifi(e.WiFi),
		}
		run = func() C.allblue_status_t { return control.open(6, unsafe.Pointer(&opts), interactive, &ch) }
	default:
		return nil, model.ErrInvalidArg
	}
	if a.err != nil {
		return nil, a.err
	}
	if err := call(run); err != nil {
		return nil, err
	}
	return &Channel{ptr: ch}, nil
}

func (c *Channel) NetInfo() (*model.NetInfo, error) {
	var info C.allblue_net_info_t
	err := call(func() C.allblue_status_t {
		return C.allblue_channel_net_info(c.ptr, &info)
	})
	if err != nil {
		return nil, err
	}
	return &model.NetInfo{
		LocalIP: C.GoString(&info.local_ip[0]), RemoteIP: C.GoString(&info.remote_ip[0]),
		LocalPort: uint16(info.local_port), RemotePort: uint16(info.remote_port),
		LocalScopeID: uint32(info.local_scope_id), RemoteScopeID: uint32(info.remote_scope_id),
	}, nil
}

func DiscoverNet(e model.NetDiscoveryOptions, emit func(Device)) (func(), error) {
	var a netArgs
	defer a.free()
	probes := nativeArray[C.allblue_udp_probe_t](&a, len(e.UdpProbes))
	for i, v := range e.UdpProbes {
		data := nativeArray[C.uint8_t](&a, len(v.Payload))
		copy(unsafe.Slice((*byte)(unsafe.Pointer(unsafe.SliceData(data))), len(data)), v.Payload)
		replyPort := v.LocalPort
		if replyPort == 0 {
			replyPort = v.ResponsePort
		}
		probes[i] = C.allblue_udp_probe_t{
			target:        C.int32_t(v.Target),
			host:          a.get(v.Host),
			port:          C.uint16_t(v.Port),
			response_port: C.uint16_t(replyPort),
			interval_ms:   C.uint32_t(v.IntervalMS),
			payload:       unsafe.SliceData(data),
			payload_len:   C.size_t(len(data)),
		}
	}
	services := nativeArray[*C.char](&a, len(e.MdnsServiceTypes))
	for i, v := range e.MdnsServiceTypes {
		services[i] = a.get(v)
	}
	candidates := nativeArray[C.allblue_net_candidate_t](&a, len(e.TcpCandidates))
	for i, v := range e.TcpCandidates {
		candidates[i] = C.allblue_net_candidate_t{host: a.get(v.Host), port: C.uint16_t(v.Port)}
	}
	opts := C.allblue_net_discovery_options_t{
		struct_size:         C.sizeof_allblue_net_discovery_options_t,
		bind:                a.binding(e.Bind),
		udp_probes:          unsafe.SliceData(probes),
		udp_probe_count:     C.size_t(len(probes)),
		mdns_service_types:  unsafe.SliceData(services),
		mdns_service_count:  C.size_t(len(services)),
		tcp_candidates:      unsafe.SliceData(candidates),
		tcp_candidate_count: C.size_t(len(candidates)),
		repeat_responses:    flag(e.DeduplicateResponses != nil && !*e.DeduplicateResponses),
		mdns_destination:    a.get(e.MdnsDestination),
	}
	if a.err != nil {
		return nil, a.err
	}
	var out *C.allblue_discoverer_t
	h := cgo.NewHandle(emit)
	if err := call(func() C.allblue_status_t { return C.net_discover(&opts, C.uintptr_t(h), &out) }); err != nil {
		h.Delete()
		return nil, err
	}
	return func() { C.allblue_discover_stop(out); h.Delete() }, nil
}

//export goNetDevice
func goNetDevice(p *C.allblue_net_detail_t, token C.uintptr_t) {
	n := &model.NetDetail{
		Host:                C.GoString(p.host),
		Port:                uint16(p.port),
		Protocol:            model.NetProtocol(p.protocol),
		Bind:                readBinding(p.bind),
		Hostname:            C.GoString(p.hostname),
		ServiceInstanceName: C.GoString(C.allblue_net_service_instance_name(p)),
		ServiceType:         C.GoString(p.service_type),
		RawProbeResponse:    copyBytes(p.raw_probe_response, p.raw_probe_length),
	}
	for _, t := range unsafe.Slice(p.txt_records, int(p.txt_count)) {
		n.TxtRecords = append(n.TxtRecords, model.TxtRecord{Key: C.GoString(t.key), Value: copyBytes(t.value, t.length)})
	}
	name := n.ServiceInstanceName
	if name == "" {
		name = n.Hostname
	}
	protocol := "tcp"
	if n.Protocol == model.UDP {
		protocol = "udp"
	}
	cgo.Handle(token).Value().(func(Device))(Device{
		ID:        fmt.Sprintf("%s://%s:%d", protocol, n.Host, n.Port),
		Name:      name,
		Transport: model.Net,
		Net:       n,
	})
}
