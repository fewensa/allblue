package allblue_test

import (
	"bytes"
	"context"
	"io"
	"testing"
	"time"

	"github.com/fewensa/allblue/go"
	"github.com/fewensa/allblue/go/internal/testpty"
	"github.com/fewensa/allblue/go/serial"
)

func TestSerialOpenPTY(t *testing.T) {
	m, path, err := testpty.Open()
	if err != nil {
		t.Fatal(err)
	}
	defer m.Close()
	c, err := allblue.Open(context.Background(), serial.Endpoint{Path: path, BaudRate: 115200})
	if err != nil {
		t.Fatal(err)
	}
	defer c.Close()
	frame := []byte{0, 255, 1, 13, 10}
	buf := make([]byte, len(frame))
	c.SetDeadline(time.Now().Add(time.Second))
	if _, err := m.Write(frame); err != nil {
		t.Fatal(err)
	}
	if err := c.ReadExact(buf); err != nil || !bytes.Equal(buf, frame) {
		t.Fatal(buf, err)
	}
	if _, err := c.Write(frame); err != nil {
		t.Fatal(err)
	}
	if _, err := io.ReadFull(m, buf); err != nil || !bytes.Equal(buf, frame) {
		t.Fatal(buf, err)
	}
}
