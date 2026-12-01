//go:build !linux && !darwin && !windows

package nativefetch

import (
	"errors"
	"os"
)

func lock(*os.File) error { return errors.New("native resolution requires a supported desktop host") }
