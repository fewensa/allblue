package allblue

import (
	"context"
	"github.com/fewensa/allblue/go/internal/ffi"
)

type UsbHotplugKind int

const (
	UsbAttached UsbHotplugKind = 1 + iota
	UsbPermissionGranted
	UsbDetached
)

type UsbHotplugEvent struct {
	Kind   UsbHotplugKind
	Device ALLBlueDevice
}
type UsbHotplugWatcher struct{ handle *ffi.UsbHotplug }

// WatchUsbHotplug subscribes to future Android USB attachment and grant events.
func WatchUsbHotplug() (*UsbHotplugWatcher, error) {
	watcher, err := ffi.WatchUsbHotplug()
	if err != nil {
		return nil, err
	}
	return &UsbHotplugWatcher{watcher}, nil
}
func (w *UsbHotplugWatcher) Next(ctx context.Context) (UsbHotplugEvent, error) {
	for {
		if err := ctx.Err(); err != nil {
			return UsbHotplugEvent{}, err
		}
		kind, device, err := w.handle.Next(50)
		if err != nil {
			return UsbHotplugEvent{}, err
		}
		if kind != 0 {
			return UsbHotplugEvent{UsbHotplugKind(kind), ALLBlueDevice(device)}, nil
		}
	}
}
func (w *UsbHotplugWatcher) Close() { w.handle.Close() }
