// Command allblue-setup stages the host's native libraries for cgo.
package main

import (
	"context"
	"flag"
	"fmt"
	"os"
	"os/signal"
	"path/filepath"
	"runtime"

	"github.com/fewensa/allblue/go/internal/nativefetch"
)

func main() {
	root := flag.String("root", "..", "ALLBlue source checkout (source builds)")
	out := flag.String("out", filepath.Join("internal", "ffi", "lib", runtime.GOOS+"_"+runtime.GOARCH), "native library destination")
	flag.Parse()
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt)
	defer stop()
	cfg, err := nativefetch.Environment(*root)
	if err == nil {
		err = cfg.Setup(ctx, *out)
	}
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
