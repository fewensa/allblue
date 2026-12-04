package ffi

/*
#include <stdlib.h>
#include <allblue/allblue.h>
*/
import "C"

import "unsafe"

type PairingDialog struct{ ptr *C.allblue_pairing_dialog_t }

type PairingPrompt struct {
	Ticket     uint64
	Kind       int32
	DeviceID   string
	Passkey    *uint32
	DisplayPIN string
}

func NewPairingDialog(timeout uint32) (*PairingDialog, error) {
	var raw *C.allblue_pairing_dialog_t
	err := call(func() C.allblue_status_t {
		return C.allblue_status_t(C.allblue_pairing_dialog_new(C.uint32_t(timeout), &raw))
	})
	if err != nil {
		return nil, err
	}
	return &PairingDialog{ptr: raw}, nil
}

func (d *PairingDialog) Take() (*PairingPrompt, error) {
	var raw *C.allblue_pairing_prompt_t
	err := call(func() C.allblue_status_t {
		return C.allblue_status_t(C.allblue_pairing_dialog_take(d.ptr, &raw))
	})
	if err != nil || raw == nil {
		return nil, err
	}
	defer C.allblue_pairing_prompt_free(raw)
	prompt := PairingPrompt{
		Ticket: uint64(raw.ticket), Kind: int32(raw.kind), DeviceID: C.GoString(raw.device_id),
		DisplayPIN: C.GoString(raw.display_pin),
	}
	if raw.passkey_or_minus_one >= 0 {
		passkey := uint32(raw.passkey_or_minus_one)
		prompt.Passkey = &passkey
	}
	return &prompt, nil
}

func (d *PairingDialog) Reply(ticket uint64, decision int32, pin string) error {
	var text *C.char
	if decision == 2 {
		text = C.CString(pin)
		defer C.free(unsafe.Pointer(text))
	}
	return call(func() C.allblue_status_t {
		return C.allblue_status_t(C.allblue_pairing_dialog_reply(d.ptr, C.uint64_t(ticket), C.int32_t(decision), text))
	})
}

func (d *PairingDialog) Cancel() { C.allblue_pairing_dialog_cancel(d.ptr) }
func (d *PairingDialog) Free()   { C.allblue_pairing_dialog_free(d.ptr) }
