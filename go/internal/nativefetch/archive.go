package nativefetch

import (
	"archive/tar"
	"archive/zip"
	"compress/gzip"
	"fmt"
	"io"
	"os"
	"path"
	"strings"
)

func cleanName(name string) (string, error) {
	if strings.ContainsAny(name, "\\:") || path.IsAbs(name) {
		return "", fmt.Errorf("unsafe archive entry %q", name)
	}
	for _, part := range strings.Split(name, "/") {
		if part == ".." {
			return "", fmt.Errorf("unsafe archive entry %q", name)
		}
	}
	return path.Clean(name), nil
}

// Only the expected library is materialized, under a fixed local filename.
func extract(archive string, a artifact, dest string) error {
	found := false
	take := func(name string, regular bool, r io.Reader) error {
		name, err := cleanName(name)
		if err != nil {
			return err
		}
		if name != a.member {
			return nil
		}
		if !regular || found {
			return fmt.Errorf("invalid or duplicate library %q", name)
		}
		found = true
		return writeFile(dest, r)
	}
	if strings.HasSuffix(a.asset, ".zip") {
		z, err := zip.OpenReader(archive)
		if err != nil {
			return err
		}
		defer z.Close()
		for _, f := range z.File {
			name, err := cleanName(f.Name)
			if err != nil {
				return err
			}
			if name != a.member {
				continue
			}
			r, err := f.Open()
			if err != nil {
				return err
			}
			err = take(name, f.Mode().IsRegular(), r)
			r.Close()
			if err != nil {
				return err
			}
		}
	} else {
		f, err := os.Open(archive)
		if err != nil {
			return err
		}
		defer f.Close()
		gz, err := gzip.NewReader(f)
		if err != nil {
			return err
		}
		defer gz.Close()
		tr := tar.NewReader(gz)
		for {
			hdr, err := tr.Next()
			if err == io.EOF {
				break
			}
			if err != nil {
				return err
			}
			if err = take(hdr.Name, hdr.FileInfo().Mode().IsRegular(), tr); err != nil {
				return err
			}
		}
	}
	if !found {
		return fmt.Errorf("archive lacks %s", a.member)
	}
	return nil
}
