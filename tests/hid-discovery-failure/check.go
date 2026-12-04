package main

import (
	"context"
	"errors"
	"fmt"
	"time"

	"github.com/fewensa/allblue/go/hid"
)

func main() {
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	arrivals, failures, err := hid.DiscoverWithErrors(ctx, nil)
	if err != nil {
		panic(err)
	}
	for range arrivals {
		panic("unexpected arrival")
	}
	var provider *hid.Error
	if err := <-failures; !errors.As(err, &provider) || provider.Code != -9 {
		panic(fmt.Sprintf("expected terminal HID I/O error, got %v", err))
	}
}
