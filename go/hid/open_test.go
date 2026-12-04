package hid

import (
	"context"
	"errors"
	"testing"
	"time"

	"github.com/fewensa/allblue/go/internal/model"
)

func TestStandaloneOpenRejectsInvalidRetryAndCancellation(t *testing.T) {
	target := Info{ID: "missing-hid"}
	if _, err := OpenContext(context.Background(), target, OpenRetry{}); !errors.Is(err, model.ErrInvalidArg) {
		t.Fatalf("invalid retry: %v", err)
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	retry := OpenRetry{MaxAttempts: 3, Delay: time.Second, Timeout: 2 * time.Second}
	if _, err := OpenContext(ctx, target, retry); !errors.Is(err, context.Canceled) {
		t.Fatalf("cancelled retry: %v", err)
	}
	if _, err := OpenContext(context.Background(), Info{}, retry); !errors.Is(err, model.ErrInvalidArg) {
		t.Fatalf("invalid collection: %v", err)
	}
}
