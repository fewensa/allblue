package ffi

/*
#include "net_bridge.h"
*/
import "C"
import (
	"context"
	"github.com/fewensa/allblue/go/internal/model"
	"runtime"
	"runtime/cgo"
	"sync"
)

func radio(p *C.allblue_wifi_radio_t) (r model.WifiRadio) {
	if p == nil {
		return
	}
	r.BSSID = C.GoString(p.bssid)
	r.Band = model.WifiBand(p.band)
	if p.has_rssi != 0 {
		v := int16(p.rssi_dbm)
		r.RSSIDBm = &v
	}
	if p.frequency_mhz != 0 {
		v := uint32(p.frequency_mhz)
		r.FrequencyMHz = &v
	}
	if p.has_timestamp != 0 {
		v := uint64(p.seen_timestamp_ms)
		r.SeenTimestampMS = &v
	}
	return
}

//export goAccessPoint
func goAccessPoint(p *C.allblue_wifi_access_point_t, token C.uintptr_t) {
	out := cgo.Handle(token).Value().(*[]model.WifiAccessPoint)
	*out = append(*out, model.WifiAccessPoint{WifiRadio: radio(C.allblue_wifi_access_point_radio(p)), SSID: C.GoString(p.ssid), Security: model.WifiSecurity(p.security)})
}

//export goHotspotInfo
func goHotspotInfo(p *C.allblue_wifi_info_t, token C.uintptr_t) {
	out := cgo.Handle(token).Value().(**model.WifiHotspotInfo)
	*out = &model.WifiHotspotInfo{
		WifiRadio: radio(C.allblue_wifi_info_radio(p)),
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
	owner *hotspotOwner
}

// A watch retains the state but must not keep an abandoned owner alive.
type hotspotOwner struct {
	state *hotspotState
	close func() error
}

type hotspotState struct {
	mu      sync.Mutex
	raw     *C.allblue_wifi_session_t
	done    chan struct{}
	watches sync.WaitGroup
}

func (s *WifiHotspotSession) Close() error {
	if s == nil || s.owner == nil {
		return nil
	}
	return s.owner.close()
}

func (a *stringsArg) wifiConfig(e model.WifiHotspotConfig) C.allblue_wifi_config_t {
	return C.allblue_wifi_config_t{
		struct_size:  C.sizeof_allblue_wifi_config_t,
		ssid:         a.get(e.SSID),
		match_prefix: flag(e.Match == model.Prefix),
		persistent:   flag(e.Persistent),
		security:     C.int32_t(e.Security),
		passphrase:   a.get(e.Passphrase),
		timeout_ms:   C.uint32_t(e.TimeoutMS),
	}
}

func withWifiConfig(ctx context.Context, e model.WifiHotspotConfig, run func(*C.allblue_wifi_config_t) error) error {
	var a stringsArg
	defer a.free()
	if e.Match != model.Exact && e.Match != model.Prefix {
		return model.ErrInvalidArg
	}
	if err := model.ContextError(ctx.Err()); err != nil {
		return err
	}
	if e.Security == model.WifiSecurityUnsupported {
		return model.ErrUnsupported
	}
	token := C.allblue_wifi_cancellation_new()
	if token == nil {
		return &model.Error{Code: -10, Message: "Cannot allocate cancellation token"}
	}
	defer C.allblue_wifi_cancellation_free(token)
	done := make(chan struct{})
	stop := context.AfterFunc(ctx, func() { C.allblue_wifi_cancel(token); close(done) })
	defer func() {
		if !stop() {
			<-done
		}
	}()
	opts := a.wifiConfig(e)
	opts.cancellation = token
	if a.err != nil {
		return a.err
	}
	return run(&opts)
}

func WifiConnect(ctx context.Context, e model.WifiHotspotConfig) (*WifiHotspotSession, error) {
	var info *model.WifiHotspotInfo
	h := cgo.NewHandle(&info)
	defer h.Delete()
	var out *C.allblue_wifi_session_t
	if err := withWifiConfig(ctx, e, func(opts *C.allblue_wifi_config_t) error {
		return call(func() C.allblue_status_t { return C.wifi_connect(opts, C.uintptr_t(h), &out) })
	}); err != nil {
		if ctx.Err() != nil {
			return nil, model.ContextError(ctx.Err())
		}
		return nil, err
	}
	closeSession := sync.OnceValue(func() error { return call(func() C.allblue_status_t { return C.allblue_wifi_session_close(out) }) })
	if err := model.ContextError(ctx.Err()); err != nil {
		closeSession()
		return nil, err
	}
	if info == nil {
		closeSession()
		return nil, &model.Error{Code: -10, Message: "Missing hotspot session info"}
	}
	session := &hotspotState{raw: out, done: make(chan struct{})}
	owner := &hotspotOwner{state: session}
	owner.close = sync.OnceValue(func() error {
		session.mu.Lock()
		session.raw = nil
		close(session.done)
		session.mu.Unlock()
		err := closeSession()
		session.watches.Wait()
		return err
	})
	// Native teardown may block. Keep the finalizer queue available.
	runtime.SetFinalizer(owner, func(o *hotspotOwner) { go o.close() })
	return &WifiHotspotSession{Info: *info, owner: owner}, nil
}
