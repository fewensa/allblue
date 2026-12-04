package main

import (
	"context"
	"fmt"
	"io"
	"os"
	"strconv"
	"time"

	"github.com/fewensa/allblue/go"
	abnet "github.com/fewensa/allblue/go/net"
)

func exchange() (err error) {
	port, err := strconv.ParseUint(os.Getenv("TCP_PORT"), 10, 16)
	if err != nil {
		return err
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	channel, err := allblue.Open(ctx, abnet.TcpEndpoint{Host: "127.0.0.1", Port: uint16(port)})
	if err != nil {
		return err
	}
	defer func() {
		closeErr := channel.Close()
		if err == nil {
			err = closeErr
		}
	}()
	if err := channel.SetDeadline(time.Now().Add(5 * time.Second)); err != nil {
		return err
	}
	if n, err := channel.Write([]byte("A")); err != nil || n != 1 {
		return fmt.Errorf("write returned %d, %v", n, err)
	}
	var reply [1]byte
	if _, err := io.ReadFull(channel, reply[:]); err != nil {
		return err
	}
	if reply[0] != 'B' {
		return fmt.Errorf("unexpected reply %x", reply)
	}
	return nil
}

func main() {
	if err := exchange(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
