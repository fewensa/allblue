package classic_test

import (
	"context"
	"errors"
	"os"
	"runtime"
	"testing"
	"time"

	"github.com/fewensa/allblue/go"
	"github.com/fewensa/allblue/go/classic"
	"github.com/fewensa/allblue/go/internal/model"
)

func TestAccessoryHostCapability(t *testing.T) {
	if os.Getenv("ALLBLUE_MFI_FIXTURE") != "" {
		t.Skip("The fixture models an ExternalAccessory host")
	}
	if runtime.GOOS != "ios" {
		if err := classic.ShowAccessoryPicker(context.Background()); !errors.Is(err, model.ErrUnsupported) {
			t.Fatalf("picker error = %v, want unsupported", err)
		}
	}
	if runtime.GOOS != "ios" && runtime.GOOS != "darwin" {
		if _, err := classic.WatchAccessories(context.Background()); !errors.Is(err, model.ErrUnsupported) {
			t.Fatalf("watch error = %v, want unsupported", err)
		}
	}
}

func TestAccessoryContext(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if err := classic.ShowAccessoryPicker(ctx); !errors.Is(err, context.Canceled) {
		t.Fatalf("picker error = %v, want cancelled", err)
	}
	if _, err := classic.WatchAccessories(ctx); !errors.Is(err, context.Canceled) {
		t.Fatalf("watch error = %v, want cancelled", err)
	}
	expired, cancelExpired := context.WithDeadline(context.Background(), time.Now().Add(-time.Second))
	defer cancelExpired()
	if err := classic.ShowAccessoryPicker(expired); !errors.Is(err, context.DeadlineExceeded) {
		t.Fatalf("picker error = %v, want deadline exceeded", err)
	}
}

func TestAccessoryFixture(t *testing.T) {
	if os.Getenv("ALLBLUE_MFI_FIXTURE") == "" {
		t.Skip("Run with the MFi ABI fixture")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	if err := classic.ShowAccessoryPicker(ctx); !errors.Is(err, context.Canceled) {
		t.Fatalf("first picker must cancel, got %v", err)
	}
	watch, err := classic.WatchAccessories(ctx)
	if err != nil {
		t.Fatal(err)
	}
	defer watch.Close()
	if err := classic.ShowAccessoryPicker(ctx); err != nil {
		t.Fatal(err)
	}
	for _, attached := range []bool{true, false} {
		event, err := watch.Next()
		if err != nil || event.Attached != attached || event.Device.ID != "73" ||
			len(event.Device.MFiProtocols) != 1 || event.Device.MFiProtocols[0] != "com.example.meter" {
			t.Fatalf("unexpected accessory event %+v, %v", event, err)
		}
	}
	devices, err := allblue.Devices(allblue.TransportClassic, func(device allblue.Device) bool { return device.ID == "73" })
	if err != nil || len(devices) != 1 {
		t.Fatalf("unexpected accessory snapshot %+v, %v", devices, err)
	}
	channel, err := allblue.OpenWithOptions(ctx,
		classic.Endpoint{DeviceID: devices[0].ID, MFiProtocol: "com.example.meter"}, allblue.OpenOptions{})
	if err != nil {
		t.Fatal(err)
	}
	defer channel.Close()
	if err := channel.SetDeadline(time.Now().Add(time.Second)); err != nil {
		t.Fatal(err)
	}
	if _, err := channel.Write([]byte("A")); err != nil {
		t.Fatal(err)
	}
	var echo [1]byte
	if err := channel.ReadExact(echo[:]); err != nil || echo[0] != 'A' {
		t.Fatalf("accessory echo = %q, %v", echo, err)
	}
	if err := watch.Close(); err != nil {
		t.Fatal(err)
	}
	reopened, err := classic.WatchAccessories(ctx)
	if err != nil {
		t.Fatal(err)
	}
	defer reopened.Close()
}
