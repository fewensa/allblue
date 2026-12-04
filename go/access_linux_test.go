//go:build linux

package allblue_test

import (
	"context"
	"os"
	"syscall"
	"testing"

	"github.com/fewensa/allblue/go"
	"github.com/fewensa/allblue/go/usb"
)

func TestAccessOwnsPreparedDescriptor(t *testing.T) {
	input, err := os.Open(os.DevNull)
	if err != nil {
		t.Fatal(err)
	}
	defer input.Close()
	fd := int32(input.Fd())
	endpoint := usb.Endpoint{VID: 0x1209, PID: 1, DeviceID: "captured-attachment", AndroidFD: &fd}
	result, err := allblue.RequestAccess(context.Background(), allblue.OpenAccessRequest(endpoint))
	if err != nil {
		t.Fatal(err)
	}
	defer result.Close()
	target, ok := result.Endpoint.(usb.Endpoint)
	if result.Status != allblue.AccessReady || !ok || target.AndroidFD == nil ||
		*target.AndroidFD == fd || target.DeviceID != endpoint.DeviceID {
		t.Fatalf("unexpected prepared endpoint %+v", result)
	}
	if err := input.Close(); err != nil {
		t.Fatal(err)
	}
	var stat syscall.Stat_t
	if err := syscall.Fstat(int(*target.AndroidFD), &stat); err != nil {
		t.Fatalf("prepared descriptor closed early: %v", err)
	}
	if err := result.Close(); err != nil {
		t.Fatal(err)
	}
	if err := syscall.Fstat(int(*target.AndroidFD), &stat); err != syscall.EBADF {
		t.Fatalf("prepared descriptor after result close: %v", err)
	}
}
