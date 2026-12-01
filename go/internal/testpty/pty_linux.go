// Package testpty opens a real Linux pseudo-terminal for serial conformance tests.
package testpty

/*
#cgo LDFLAGS: -lutil
#include <pty.h>
#include <unistd.h>
*/
import "C"
import "os"

func Open() (*os.File, string, error) {
	var m, s C.int
	var name [256]C.char
	if rc, err := C.openpty(&m, &s, &name[0], nil, nil); rc != 0 {
		return nil, "", err
	}
	C.close(s)
	return os.NewFile(uintptr(m), "pty-master"), C.GoString(&name[0]), nil
}
