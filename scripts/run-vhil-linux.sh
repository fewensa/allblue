#!/usr/bin/env bash
# Run the production Linux transports against virtual kernel devices.
set -euo pipefail
export CARGO_BUILD_JOBS=4
cd "$(dirname "$0")/.."
manifest=rust/Cargo.toml
require=${ALLBLUE_VHIL_REQUIRE_ALL:-0}
if [[ -n ${CI:-} ]]; then require=${ALLBLUE_VHIL_REQUIRE_ALL:-1}; fi
export ALLBLUE_VHIL_REQUIRE_ALL=$require

cargo test --manifest-path "$manifest" -p allblue-hwsim --test vhil_linux unix_pty
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
cargo test --manifest-path "$manifest" -p allblue-hwsim --test vhil_linux --no-run \
    --message-format=json > "$tmp/build.json"
binary=$(python3 - "$tmp/build.json" <<'PY'
import json
import sys
with open(sys.argv[1]) as messages:
    for line in messages:
        m = json.loads(line)
        if m.get("executable") and m["target"]["name"] == "vhil_linux":
            print(m["executable"])
            break
    else:
        sys.exit("Missing Linux integration test executable")
PY
)
root=()
privileged=0
if (( EUID == 0 )); then
    privileged=1
elif command -v sudo >/dev/null && sudo -n true 2>/dev/null; then
    root=(sudo -n)
    privileged=1
fi
if (( privileged )) && command -v modprobe >/dev/null; then
    for module in uhid hci_vhci usbip-core vhci-hcd; do
        "${root[@]}" modprobe "$module" || echo "Host module unavailable: $module" >&2
    done
fi
# Run the compiled binary with the credentials needed for new hidraw and usbfs
# nodes. This also covers nodes created after enumeration without global ACLs.
host_ready() {
    "${root[@]}" bash -c 'exec 3<>/dev/uhid 4<>/dev/vhci' 2>/dev/null &&
        "${root[@]}" test -w /sys/devices/platform/vhci_hcd.0/attach &&
        command -v dbus-daemon >/dev/null &&
        { command -v btvirt >/dev/null || [[ -x /usr/libexec/bluetooth/btvirt || -x /usr/lib/bluetooth/btvirt ]]; } &&
        { command -v bluetoothd >/dev/null || [[ -x /usr/libexec/bluetooth/bluetoothd || -x /usr/lib/bluetooth/bluetoothd ]]; } &&
        ! pgrep -x bluetoothd >/dev/null && ! compgen -G '/sys/class/bluetooth/hci*' >/dev/null
}

if [[ $require != 1 ]] || host_ready; then
    "${root[@]}" env ALLBLUE_VHIL_REQUIRE_ALL="$require" timeout 10m "$binary" \
        --skip unix_pty --nocapture --test-threads=1
    exit 0
fi

if ! "${root[@]}" bash -c 'exec 3<>/dev/kvm' 2>/dev/null; then
    echo "Full vHIL requires virtual buses on the host or usable /dev/kvm." >&2
    exit 1
fi
if ! command -v qemu-system-x86_64 >/dev/null || ! command -v qemu-img >/dev/null ||
    ! command -v cloud-localds >/dev/null; then
    "${root[@]}" apt-get update
    "${root[@]}" apt-get install -y --no-install-recommends qemu-system-x86 qemu-utils cloud-image-utils
fi
mkdir "$tmp/share"
cp "$binary" "$tmp/share/vhil_linux"
# The guest kernel can run a test binary built with a newer host C library.
mkdir "$tmp/share/lib"
ldd "$binary" | awk '/=> \// { print $3 } /^\s*\// { print $1 }' |
    while read -r lib; do cp -L "$lib" "$tmp/share/lib/"; done
cp -L /lib64/ld-linux-x86-64.so.2 "$tmp/share/lib/"

base=https://cloud-images.ubuntu.com/noble/current
name=noble-server-cloudimg-amd64.img
curl -fsSL --retry 3 "$base/SHA256SUMS" -o "$tmp/SHA256SUMS"
curl -fsSL --retry 3 "$base/$name" -o "$tmp/$name"
(cd "$tmp" && awk -v file="$name" '$2 == "*"file || $2 == file' SHA256SUMS | sha256sum --strict -c -)
qemu-img resize "$tmp/$name" 8G
cat > "$tmp/meta-data" <<'META'
instance-id: allblue-vhil
local-hostname: allblue-vhil
META
cat > "$tmp/user-data" <<'GUEST'
#!/bin/bash
set -euo pipefail
finish() {
    rc=$?
    echo "$rc" > /dev/virtio-ports/org.allblue.result
    poweroff
}
trap finish EXIT
export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends "linux-modules-extra-$(uname -r)" bluez bluez-test-tools dbus
systemctl mask --runtime --now bluetooth.service
for module in 9pnet_virtio uhid hci_vhci usbip-core vhci-hcd; do modprobe "$module"; done
mkdir -p /mnt/vhil
mount -t 9p -o trans=virtio,version=9p2000.L,ro vhil /mnt/vhil
export ALLBLUE_VHIL_REQUIRE_ALL=1
timeout 10m /mnt/vhil/lib/ld-linux-x86-64.so.2 --library-path /mnt/vhil/lib \
    /mnt/vhil/vhil_linux --test-threads=1 --nocapture
GUEST
cloud-localds "$tmp/seed.img" "$tmp/user-data" "$tmp/meta-data"
"${root[@]}" timeout 25m qemu-system-x86_64 -enable-kvm -cpu host -smp 2 -m 2048 \
    -nodefaults -nographic -serial mon:stdio -no-reboot \
    -drive "file=$tmp/$name,if=virtio,format=qcow2" \
    -drive "file=$tmp/seed.img,if=virtio,format=raw,readonly=on" \
    -netdev user,id=net0 -device virtio-net-pci,netdev=net0 \
    -virtfs "local,path=$tmp/share,mount_tag=vhil,security_model=none,readonly=on" \
    -device virtio-serial-pci -chardev "file,id=result,path=$tmp/result" \
    -device virtserialport,chardev=result,name=org.allblue.result
[[ $(cat "$tmp/result") == 0 ]] || { echo "Guest vHIL failed." >&2; exit 1; }
