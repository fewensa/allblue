$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force -Path dist | Out-Null
$targets = @(
  @{ triple = "x86_64-pc-windows-msvc"; arch = "x86_64" },
  @{ triple = "i686-pc-windows-msvc"; arch = "i686" },
  @{ triple = "aarch64-pc-windows-msvc"; arch = "aarch64" }
)
foreach ($entry in $targets) {
  cargo build --manifest-path rust/Cargo.toml `
    -p allblue-ffi -p allblue-hid-ffi --profile release-ffi `
    --target $entry.triple
  if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
  $out = "rust/target/$($entry.triple)/release-ffi"
  foreach ($pkg in @("allblue", "allblue-hid")) {
    $stem = $pkg.Replace("-", "_")
    $stage = Join-Path $env:RUNNER_TEMP "win-$pkg-$($entry.arch)"
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $stage
    New-Item -ItemType Directory -Force -Path "$stage/bin", "$stage/lib", "$stage/include/allblue" | Out-Null
    Copy-Item "$out/${stem}.dll" "$stage/bin/${stem}.dll"
    Copy-Item "$out/${stem}.dll.lib" "$stage/lib/${stem}.dll.lib"
    Copy-Item "$out/${stem}.lib" "$stage/lib/${stem}_static.lib"
    python scripts/public_headers.py stage "c/include/allblue/${stem}.h" "$stage/include/allblue/${stem}.h"
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    $archive = "dist/${pkg}-v$($env:VERSION)-windows-$($entry.arch).zip"
    python -c "import pathlib, zipfile; root = pathlib.Path(r'$stage'); z = zipfile.ZipFile(r'$archive', 'w', zipfile.ZIP_DEFLATED); [z.write(p, p.relative_to(root).as_posix()) for p in sorted(root.rglob('*')) if p.is_file()]; z.close()"
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
  }
}
