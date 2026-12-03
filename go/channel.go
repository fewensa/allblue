package allblue

import (
	"context"
	"errors"
	"io"
	"sync"
	"sync/atomic"
	"time"

	"github.com/fewensa/allblue/go/internal/ffi"
	"github.com/fewensa/allblue/go/internal/lifetime"
	"github.com/fewensa/allblue/go/internal/model"
)

type WriteMode = model.WriteMode

const (
	WriteDefault WriteMode = iota
	WriteSinglePacket
	WriteChunked
	WriteIvtFF03
	WriteCustomFlow     WriteMode = 1000
	WriteModeCustomFlow           = WriteCustomFlow
)

type FlowDecision = model.FlowDecision
type CustomFlowConfig = model.CustomFlowConfig
type ConnectionState = model.ConnectionState

// Packet owns one incoming payload. UUIDs are empty when the source is unknown.
type Packet = model.Packet
type PacketKind = model.PacketKind

const (
	PacketData        = model.PacketData
	PacketFlowControl = model.PacketFlowControl
)

const (
	StateConnecting ConnectionState = iota
	StateConnected
	StateDisconnecting
	StateDisconnected
)

var _ io.ReadWriteCloser = (*Channel)(nil)

// ALLBlueChannel is the public alias for Channel.
type ALLBlueChannel = Channel

// Channel owns a native byte stream. Its methods may be used concurrently.
type Channel struct {
	raw           *ffi.Channel
	owner         *lifetime.Owner
	readDeadline  atomic.Pointer[time.Time]
	writeMu       sync.Mutex
	writeDeadline time.Time
	writeChanged  chan struct{}
}

func newChannel(raw *ffi.Channel) *Channel {
	return &Channel{raw: raw, owner: lifetime.New(), writeChanged: make(chan struct{})}
}

func (c *Channel) Close() error { return c.owner.Close(c.raw.Close, c.raw.Free) }
func (c *Channel) State() ConnectionState {
	if !c.owner.Start() {
		return StateDisconnected
	}
	defer c.owner.End()
	return c.raw.State()
}

func (c *Channel) MaxPacketSize() int {
	if !c.owner.Start() {
		return 0
	}
	defer c.owner.End()
	return c.raw.MaxPacketSize()
}

func (c *Channel) SetCustomFlow(config CustomFlowConfig) error {
	if !c.owner.Start() {
		return ErrDisconnected
	}
	defer c.owner.End()
	return c.raw.SetFlow(config)
}

func (c *Channel) ClearReadBuffer() error {
	if !c.owner.Start() {
		return ErrDisconnected
	}
	defer c.owner.End()
	return c.raw.Clear()
}

func (c *Channel) Read(p []byte) (int, error)    { return c.read(p, false) }
func (c *Channel) TryRead(p []byte) (int, error) { return c.read(p, true) }
func (c *Channel) ReadExact(p []byte) error      { _, err := io.ReadFull(c, p); return err }
func (c *Channel) read(p []byte, try bool) (int, error) {
	if len(p) == 0 {
		return 0, nil
	}
	if !c.owner.Start() {
		return 0, io.EOF
	}
	defer c.owner.End()
	for {
		// Short native waits allow deadline changes to wake a read already in flight.
		wait := 50 * time.Millisecond
		if d := c.readDeadline.Load(); !try && d != nil && !d.IsZero() {
			left := time.Until(*d)
			if left <= 0 {
				return 0, ErrTimeout
			}
			wait = min(wait, left)
		}
		n, err := c.raw.Read(p, milliseconds(wait), try)
		if !try && errors.Is(err, ErrTimeout) {
			continue
		}
		if errors.Is(err, ErrDisconnected) {
			return n, io.EOF
		}
		return n, err
	}
}

func (c *Channel) SetReadDeadline(t time.Time) error {
	if !c.owner.Start() {
		return ErrDisconnected
	}
	defer c.owner.End()
	c.readDeadline.Store(&t)
	return nil
}

func (c *Channel) SetWriteDeadline(t time.Time) error {
	if !c.owner.Start() {
		return ErrDisconnected
	}
	defer c.owner.End()
	c.writeMu.Lock()
	defer c.writeMu.Unlock()
	c.writeDeadline = t
	close(c.writeChanged)
	c.writeChanged = make(chan struct{})
	return nil
}

func (c *Channel) SetDeadline(t time.Time) error {
	if err := c.SetReadDeadline(t); err != nil {
		return err
	}
	return c.SetWriteDeadline(t)
}

func (c *Channel) WriteCharacteristic(p []byte, characteristicUUID string, withResponse *bool, mode WriteMode) error {
	if !c.owner.Start() {
		return io.ErrClosedPipe
	}
	defer c.owner.End()
	return c.raw.WriteCharacteristic(p, characteristicUUID, withResponse, mode)
}

func (c *Channel) Write(p []byte) (int, error) {
	if err := c.WriteWithMode(p, WriteDefault); err != nil {
		return 0, err
	}
	return len(p), nil
}

func (c *Channel) writeTime() (time.Time, <-chan struct{}) {
	c.writeMu.Lock()
	defer c.writeMu.Unlock()
	return c.writeDeadline, c.writeChanged
}

// WriteWithMode interrupts an expired in-flight native write by closing the channel.
func (c *Channel) WriteWithMode(p []byte, mode WriteMode) error {
	if !c.owner.Start() {
		return io.ErrClosedPipe
	}
	deadline, changed := c.writeTime()
	if !deadline.IsZero() && !time.Now().Before(deadline) {
		c.owner.End()
		return ErrTimeout
	}
	done := make(chan error, 1)
	go func() {
		defer c.owner.End()
		err := c.raw.Write(p, mode)
		if errors.Is(err, ErrDisconnected) {
			err = errors.Join(io.ErrClosedPipe, err)
		}
		done <- err
	}()
	for {
		var tick <-chan time.Time
		var timer *time.Timer
		if !deadline.IsZero() {
			timer = time.NewTimer(time.Until(deadline))
			tick = timer.C
		}
		select {
		case err := <-done:
			if timer != nil {
				timer.Stop()
			}
			return err
		case <-changed:
			if timer != nil {
				timer.Stop()
			}
			deadline, changed = c.writeTime()
		case <-tick:
			if latest, signal := c.writeTime(); signal != changed {
				deadline, changed = latest, signal
				continue
			}
			select {
			case err := <-done:
				return err
			default:
			}
			c.Close()
			<-done
			return ErrTimeout
		}
	}
}

// Watch receives independent byte-stream chunks. A full subscription drops new chunks.
func (c *Channel) Watch(ctx context.Context) <-chan []byte {
	return subscribeData(ctx, c, c.raw.Watch)
}

// WatchPackets preserves incoming packet boundaries. A full subscription drops new packets.
func (c *Channel) WatchPackets(ctx context.Context) <-chan Packet {
	return subscribeData(ctx, c, c.raw.WatchPackets)
}

func subscribeData[T any](ctx context.Context, c *Channel, register func(func(T)) (func(), error)) <-chan T {
	disconnected := make(chan struct{})
	var once sync.Once
	return lifetime.Subscribe(ctx, c.owner, disconnected, func(emit func(T)) (func(), error) {
		stop, err := register(emit)
		if err != nil {
			return nil, err
		}
		state := func(s ConnectionState) {
			if s == StateDisconnected {
				once.Do(func() { close(disconnected) })
			}
		}
		unstate, err := c.raw.WatchState(state)
		if err != nil {
			stop()
			return nil, err
		}
		state(c.raw.State())
		return func() { unstate(); stop() }, nil
	})
}

func (c *Channel) WatchState(ctx context.Context) <-chan ConnectionState {
	disconnected := make(chan struct{})
	var once sync.Once
	return lifetime.Subscribe(ctx, c.owner, disconnected, func(emit func(ConnectionState)) (func(), error) {
		notify := func(s ConnectionState) {
			if s == StateDisconnected {
				once.Do(func() { emit(s); close(disconnected) })
				return
			}
			emit(s)
		}
		stop, err := c.raw.WatchState(notify)
		if err == nil && c.raw.State() == StateDisconnected {
			notify(StateDisconnected)
		}
		return stop, err
	})
}
