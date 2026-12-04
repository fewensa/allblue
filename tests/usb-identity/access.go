package main

import (
	"context"
	"errors"
	"fmt"
	"os"
	"time"

	blue "github.com/fewensa/allblue/go"
	"github.com/fewensa/allblue/go/usb"
)

func check(err error) {
	if err != nil {
		panic(err)
	}
}

func expectFailure(ctx context.Context, ep blue.Endpoint, interactive bool, expected error) {
	ch, err := blue.OpenWithOptions(ctx, ep, blue.OpenOptions{Interactive: interactive})
	if ch != nil {
		ch.Close()
		panic("opened unexpected channel")
	}
	if !errors.Is(err, expected) {
		panic("expected " + expected.Error() + ", got " + fmt.Sprint(err))
	}
}

func nativeFD(ctx context.Context) {
	f, err := os.Open("/dev/null")
	check(err)
	defer f.Close()
	fd := int32(f.Fd())
	ep := usb.Endpoint{VID: 0x1209, PID: 1, DeviceID: "borrowed-fd", AndroidFD: &fd, InterfaceNumber: -1}
	for _, interactive := range []bool{false, true} {
		expectFailure(ctx, ep, interactive, blue.ErrInvalidArg)
		_, err = f.Stat()
		check(err)
	}
}

func main() {
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	if len(os.Args) > 1 && os.Args[1] == "--native-fd" {
		nativeFD(ctx)
		return
	}
	rows, err := blue.Devices(blue.TransportUsb, nil)
	check(err)
	if len(rows) != 2 {
		panic("expected two USB attachments")
	}
	for i, id := range []string{"attachment-a", "attachment-b"} {
		if rows[i].ID != id || rows[i].Usb.SerialNumber != "" {
			panic("wrong initial attachment")
		}
		ep, err := rows[i].ToEndpoint()
		check(err)
		expectFailure(ctx, ep, false, blue.ErrPermission)
		switch os.Getenv("USB_FIXTURE_REPLY") {
		case "denied":
			expectFailure(ctx, ep, true, blue.ErrPermission)
			continue
		case "timeout":
			expectFailure(ctx, ep, true, blue.ErrTimeout)
			continue
		}
		ch, err := blue.OpenWithOptions(ctx, ep, blue.OpenOptions{Interactive: true})
		check(err)
		func() {
			defer ch.Close()
			check(ch.WriteWithMode([]byte{0x53}, blue.WriteDefault))
			check(ch.SetDeadline(time.Now().Add(2 * time.Second)))
			var bytes [1]byte
			check(ch.ReadExact(bytes[:]))
			if bytes[0] != 'A'+byte(i) {
				panic("wrong attachment receipt")
			}
		}()
		if i == 0 {
			expectFailure(ctx, ep, true, blue.ErrNotFound)
		}
	}
}
