package classic_test

import (
	"context"
	"errors"
	"runtime"
	"testing"
	"time"

	"github.com/fewensa/allblue/go/classic"
	"github.com/fewensa/allblue/go/internal/model"
)

func TestAccessoryHostCapability(t *testing.T) {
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
