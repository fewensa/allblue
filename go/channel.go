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
	reasonMu      sync.RWMutex
	terminal      *DisconnectReason
	released      bool
	ble           bool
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

func (c *Channel) Close() error {
	return c.owner.Close(c.raw.Close, func() {
		c.reasonMu.Lock()
		c.terminal = c.raw.DisconnectReason()
		c.released = true
		c.reasonMu.Unlock()
		c.raw.Free()
	})
}
func (c *Channel) State() ConnectionState {
	c.reasonMu.RLock()
	defer c.reasonMu.RUnlock()
	if c.released {
		return StateDisconnected
	}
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

func (c *Channel) Read(p []byte) (int, error)    { return c.ReadContext(context.Background(), p) }
func (c *Channel) TryRead(p []byte) (int, error) { return c.read(context.Background(), p, true) }
func (c *Channel) ReadExact(p []byte) error      { _, err := io.ReadFull(c, p); return err }

// ReadContext waits for data until ctx ends or the channel read deadline expires.
func (c *Channel) ReadContext(ctx context.Context, p []byte) (int, error) {
	return c.read(ctx, p, false)
}

func (c *Channel) read(ctx context.Context, p []byte, try bool) (int, error) {
	if err := model.ContextError(ctx.Err()); err != nil {
		return 0, err
	}
	if len(p) == 0 {
		return 0, nil
	}
	if !c.owner.Start() {
		return 0, io.EOF
	}
	defer c.owner.End()
	for {
		if err := model.ContextError(ctx.Err()); err != nil {
			return 0, err
		}
		// Short native waits allow deadline changes to wake a read already in flight.
		wait := 50 * time.Millisecond
		if d, ok := ctx.Deadline(); ok {
			left := time.Until(d)
			if left <= 0 {
				if err := model.ContextError(ctx.Err()); err != nil {
					return 0, err
				}
				return 0, model.ContextError(context.DeadlineExceeded)
			}
			wait = min(wait, left)
		}
		if d := c.readDeadline.Load(); !try && d != nil && !d.IsZero() {
			left := time.Until(*d)
			if left <= 0 {
				return 0, model.ContextError(context.DeadlineExceeded)
			}
			wait = min(wait, left)
		}
		n, err := c.raw.Read(p, milliseconds(wait), try)
		if !try && errors.Is(err, ErrTimeout) {
			continue
		}
		if errors.Is(err, ErrDisconnected) {
			if cause := model.ContextError(ctx.Err()); cause != nil {
				return n, cause
			}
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
	return c.WriteContext(context.Background(), p)
}

// WriteContext closes the channel to interrupt a blocked native write if ctx ends.
func (c *Channel) WriteContext(ctx context.Context, p []byte) (int, error) {
	if err := c.writeWithContext(ctx, p, WriteDefault); err != nil {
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
	return c.writeWithContext(context.Background(), p, mode)
}

func (c *Channel) writeWithContext(ctx context.Context, p []byte, mode WriteMode) error {
	if err := model.ContextError(ctx.Err()); err != nil {
		return err
	}
	if !c.owner.Start() {
		return io.ErrClosedPipe
	}
	deadline, changed := c.writeTime()
	if !deadline.IsZero() && !time.Now().Before(deadline) {
		c.owner.End()
		return model.ContextError(context.DeadlineExceeded)
	}
	ticket, err := c.raw.PrepareWrite()
	if err != nil {
		c.owner.End()
		return err
	}
	done := make(chan error, 1)
	go func() {
		defer c.owner.End()
		_, err := ticket.Execute(p, WriteOptions{Mode: mode}, nil)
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
		case <-ctx.Done():
			if timer != nil {
				timer.Stop()
			}
			select {
			case err := <-done:
				return err
			default:
			}
			c.Close()
			<-done
			return model.ContextError(ctx.Err())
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
			return model.ContextError(context.DeadlineExceeded)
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
