"""Write the receipt only after the clean consumer and its fixture have passed."""
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys


def main():
    lane, version = sys.argv[1:]
    node_arch = {"x86_64": "x64", "aarch64": "arm64"}.get(platform.machine(), platform.machine())
    artifact_globs = {
        "rust": ["target/debug/published_consumer"],
        "c_cpp": ["native-cache/v*/allblue/*/lib/liballblue.so"],
        "zig": ["native-cache/v*/allblue/*/lib/liballblue.so"],
        "python": ["venv/lib/python*/site-packages/allblue/_libs/liballblue.so"],
        "go": ["native/liballblue.a"],
        "ts-node": ["native-cache/v*/allblue/*/lib/liballblue.so",
                    f"node_modules/@allbluex/node/prebuilds/linux-{node_arch}/allblue_node.node"],
        "ts-web": ["build/allblue_wasm.wasm"],
        "ts-miniapp": ["node_modules/@allbluex/miniapp/build/index.mjs"],
        "jvm": [f"build/install/consumer/lib/allblue-jni-{version}.jar"],
        "dotnet": ["bin/Debug/*/runtimes/linux-x64/native/liballblue.so"],
        "swift": [".build/artifacts/**/ALLBlue.xcframework/macos-*/ALLBlue.framework/Versions/A/ALLBlue"],
        "dart": ["build/linux/*/*/bundle/lib/liballblue.so"],
    }
    assets = {}
    for pattern in artifact_globs[lane]:
        paths = sorted(Path.cwd().glob(pattern))
        if not paths:
            raise RuntimeError(f"No installed artifact matched {pattern}")
        for path in paths:
            assets[str(path.relative_to(Path.cwd()))] = hashlib.sha256(path.read_bytes()).hexdigest()

    fixture = {"ts-web": "Chromium with CDP and W3C simulated devices",
               "ts-miniapp": "Node with mocked WeChat, UniApp and Taro host methods"}.get(lane, "host loopback")
    transport = {"ts-web": "BLE, USB, serial and HID", "ts-miniapp": "BLE, TCP and UDP"}.get(lane, "tcp")
    result = {"ts-web": "browser transport scenarios passed",
              "ts-miniapp": "package entry points, host scenarios and request/reply passed"}.get(
                  lane, "open, write 0x41, read 0x42, close")
    receipt = {"sdk": lane, "version": version, "platform": platform.platform(),
               "arch": platform.machine(), "transport": transport, "fixture": fixture,
               "result": result, "artifact_sha256": assets}
    if Path("ble-fixture-commit").is_file():
        managed_fixture = lane in {"dotnet", "jvm", "zig"}
        receipt["ble"] = {
            "fixture": "private Linux BlueZ D-Bus service" if managed_fixture else "tagged Linux ble_sdk_fixture",
            "tag_commit": Path("ble-fixture-commit").read_text().strip(),
            "callers": {"dotnet": ["C#"], "jvm": ["Java", "Kotlin"], "zig": ["Zig"],
                        "rust": ["Rust sync", "Rust async"], "dart": ["Flutter Linux"],
                        "c_cpp": ["C11", "C++17 RAII", "C++17 no-throw"], "go": ["Go"],
                        "python": ["Python sync", "Python async"], "ts-node": ["Node"]}[lane],
            "checks": (["512-byte characteristic read", "paced 42-byte write", "exact IVT payloads"]
                       if managed_fixture else ["adapter state", "GATT read", "IVT flow control"]),
        }
    if lane == "dart":
        receipt["device"] = os.environ["FLUTTER_DEVICE"]
    if lane in {"zig", "c_cpp", "ts-miniapp"}:
        receipt["tag_commit"] = subprocess.check_output(["git", "-C", "tagged", "rev-parse", "HEAD"], text=True).strip()
    if lane == "ts-miniapp":
        receipt["host_profiles"] = json.loads(Path("miniapp-hosts.json").read_text())
        receipt["hosts"] = sorted({profile["framework"] for profile in receipt["host_profiles"]})
        receipt["host_suites"] = sorted(path.name for path in Path("ts/packages/miniapp/test").glob("*.test.mjs"))
    Path("receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt))


if __name__ == "__main__":
    main()
