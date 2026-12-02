package ffi

/*
#include "net_bridge.h"
*/
import "C"
import (
	"github.com/fewensa/allblue/go/internal/model"
	"runtime/cgo"
	"sync"
)

//export goAccessPoint
func goAccessPoint(p *C.allblue_wifi_access_point_t, token C.uintptr_t) {
	out := cgo.Handle(token).Value().(*[]model.WifiAccessPoint)
	*out = append(*out, model.WifiAccessPoint{SSID: C.GoString(p.ssid), Security: model.WifiSecurity(p.security)})
}

//export goHotspotInfo
func goHotspotInfo(p *C.allblue_wifi_info_t, token C.uintptr_t) {
	out := cgo.Handle(token).Value().(**model.WifiHotspotInfo)
	*out = &model.WifiHotspotInfo{
		SSID:      C.GoString(p.ssid),
		GatewayIP: C.GoString(p.gateway_ip),
		PrefixLen: uint8(p.prefix_len),
		Bind:      readBinding(p.bind),
	}
}

func WifiScan(ms uint32) ([]model.WifiAccessPoint, error) {
	var points []model.WifiAccessPoint
	h := cgo.NewHandle(&points)
	defer h.Delete()
	err := call(func() C.allblue_status_t { return C.wifi_scan(C.uint32_t(ms), C.uintptr_t(h)) })
	return points, err
}

func WifiCurrent() (*model.WifiHotspotInfo, error) {
	var info *model.WifiHotspotInfo
	h := cgo.NewHandle(&info)
	defer h.Delete()
	err := call(func() C.allblue_status_t { return C.wifi_current(C.uintptr_t(h)) })
	return info, err
}

type WifiHotspotSession struct {
	Info  model.WifiHotspotInfo
	close func() error
}

func (s *WifiHotspotSession) Close() error {
	if s == nil || s.close == nil {
		return nil
	}
	return s.close()
}

func WifiConnect(e model.WifiHotspotConfig) (*WifiHotspotSession, error) {
	var a stringsArg
	defer a.free()
	if e.Match != model.Exact && e.Match != model.Prefix {
		return nil, model.ErrInvalidArg
	}
	opts := C.allblue_wifi_config_t{
		struct_size:  C.sizeof_allblue_wifi_config_t,
		ssid:         a.get(e.SSID),
		match_prefix: flag(e.Match == model.Prefix),
		persistent:   flag(e.Persistent),
		security:     C.int32_t(e.Security),
		passphrase:   a.get(e.Passphrase),
		timeout_ms:   C.uint32_t(e.TimeoutMS),
	}
	if a.err != nil {
		return nil, a.err
	}
	var info *model.WifiHotspotInfo
	h := cgo.NewHandle(&info)
	defer h.Delete()
	var out *C.allblue_wifi_session_t
	if err := call(func() C.allblue_status_t { return C.wifi_connect(&opts, C.uintptr_t(h), &out) }); err != nil {
		return nil, err
	}
	closeSession := sync.OnceValue(func() error { return call(func() C.allblue_status_t { return C.allblue_wifi_session_close(out) }) })
	if info == nil {
		closeSession()
		return nil, &model.Error{Code: -10, Message: "Missing hotspot session info"}
	}
	return &WifiHotspotSession{Info: *info, close: closeSession}, nil
}
