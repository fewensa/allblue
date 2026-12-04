package ffi

/*
#include "bridge.h"
*/
import "C"

import (
	"sync"

	"github.com/fewensa/allblue/go/internal/model"
)

// A close from inside a sink callback must not wait on that callback. The
// final caller releases the native allocation after detach disables new uses.
type driverSink struct {
	lock     sync.Mutex
	ptr      *C.allblue_custom_sink_t
	active   int
	detached bool
}

func (s *driverSink) use(fn func(*C.allblue_custom_sink_t)) bool {
	s.lock.Lock()
	if s.detached {
		s.lock.Unlock()
		return false
	}
	ptr := s.ptr
	s.active++
	s.lock.Unlock()
	defer func() {
		s.lock.Lock()
		s.active--
		s.freeIfIdle()
		s.lock.Unlock()
	}()
	fn(ptr)
	return true
}

func (s *driverSink) detach() {
	s.lock.Lock()
	defer s.lock.Unlock()
	s.detached = true
	s.freeIfIdle()
}

func (s *driverSink) freeIfIdle() {
	if s.detached && s.active == 0 && s.ptr != nil {
		C.allblue_custom_sink_free(s.ptr)
		s.ptr = nil
	}
}

func (s *driverSink) Push(data []byte) {
	s.use(func(ptr *C.allblue_custom_sink_t) {
		C.allblue_custom_sink_push_data(ptr, bytesPtr(data), C.size_t(len(data)))
	})
}

func (s *driverSink) PushFlowControl(data []byte) {
	s.use(func(ptr *C.allblue_custom_sink_t) {
		C.allblue_custom_sink_push_flow_control(ptr, bytesPtr(data), C.size_t(len(data)))
	})
}

func (s *driverSink) NotifyWriteReady() {
	s.use(func(ptr *C.allblue_custom_sink_t) { C.allblue_custom_sink_notify_write_ready(ptr) })
}

func (s *driverSink) Disconnect(kind model.DisconnectKind) error {
	var err error
	if !s.use(func(ptr *C.allblue_custom_sink_t) {
		err = call(func() C.allblue_status_t { return C.allblue_custom_sink_disconnect(ptr, C.int32_t(kind)) })
	}) {
		return model.ErrDisconnected
	}
	return err
}
