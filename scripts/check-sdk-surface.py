#!/usr/bin/env python3
"""Check public declarations and wire discriminants without loading an SDK."""
import argparse
import ast
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
JVM = "jvm/allblue-api/src/main/java/io/allblue/core/"
DART = "dart/packages/allblue_core/lib/src/"
TS = "ts/packages/"
CS = "dotnet/src/ALLBlue/"
SWIFT = "swift/Sources/ALLBlue/"
RUST = "rust/crates/"
PY = "python/allblue/src/allblue/"
C = "c/include/allblue/"
ARKTS = "arkts/src/main/ets/"
# Each group lists the declaring files for the entrypoint, channel, and HID device.
SOURCES = {
    "arkts": ([ARKTS+"ALLBlue.ets"], [ARKTS+"Channel.ets"], [ARKTS+"HidDevice.ets"]),
    "rust": ([RUST+"allblue/src/client.rs"], [RUST+"allblue/src/client.rs"], [RUST+"allblue-hid/src/device.rs"]),
    "c": ([C+"allblue.h"], [C+"allblue.h"], [C+"allblue_hid.h"]),
    "cpp": ([C+"detail/discovery.hpp"], [C+"detail/channel.hpp"], [C+"detail/hid_device.hpp"]),
    "dart": ([DART+"allblue_api.dart"], [DART+"channel.dart"], ["dart/packages/allblue_hid/lib/src/hid_device.dart"]),
    "go": (["go/open.go", "go/discovery.go"], ["go/channel.go"], ["go/hid/open.go", "go/hid/device.go"]),
    "python": ([PY+"client.py"], [PY+"channel.py"], ["python/allblue-hid/src/allblue_hid/device.py"]),
    "ts-node": ([TS+"node/src/entry.ts"], [TS+"node/src/channel.ts"], [TS+"hid/src/node_hid_device.ts"]),
    "ts-web": ([TS+"web/src/web_entry.ts"], [TS+"web/src/web_channel.ts"], [TS+"hid/src/web_hid_device.ts"]),
    "ts-miniapp": ([TS+"miniapp/src/entry.ts"], [TS+"miniapp/src/channel.ts"], []),
    "jvm": (["jvm/allblue-java/src/main/java/io/allblue/java/ALLBlue.java"], [JVM+"ALLBlueChannel.java"],
            ["jvm/allblue-hid/src/main/java/io/allblue/hid/ALLBlueHidDevice.java"]),
    "zig": (["zig/src/discovery.zig"], ["zig/src/channel.zig"], ["zig/src/hid/device.zig"]),
    "dotnet": ([CS+"ALLBlue.cs"], [CS+"ALLBlueChannel.cs", CS+"ChannelWatch.cs"],
               ["dotnet/src/ALLBlue.Hid/ALLBlueHidDevice.cs"]),
    "swift": ([SWIFT+"ALLBlue.swift"], [SWIFT+"ALLBlueChannel.swift", SWIFT+"ChannelWatcher.swift"],
              ["swift/Sources/ALLBlueHid/ALLBlueHidDevice.swift"]),
}


def source(root, path):
    return re.sub(r"/\*[\s\S]*?\*/|//[^\n]*", " ", (root / path).read_text())


def snake(name):
    return re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", name).lower()


def available(sdk, group, name, text):
    upper = name[0].upper() + name[1:]
    if sdk == "python":
        cls = {"root": "ALLBlue", "channel": "Channel", "hid": "ALLBlueHidDevice"}[group]
        return any(isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)) and node.name == snake(name)
                   for item in ast.parse(text).body if isinstance(item, ast.ClassDef) and item.name == cls
                   for node in item.body)
    if sdk == "rust":
        cls = {"root":"ALLBlue", "channel":"Channel", "hid":"ALLBlueHidDevice"}[group]
        text = text.partition("impl " + cls + " {")[2].split("\n}", 1)[0]
    if sdk == "c":
        prefix = {"root": "allblue_", "channel": "allblue_channel_", "hid": "allblue_hid_"}[group]
        names = ["open_ble", "open_classic", "open_usb", "open_serial"] if group == "root" and name == "open" else [snake(name)]
        return all(re.search(r"^\w+\s+" + prefix + n + r"\(", text, re.M) for n in names)
    if sdk == "cpp":
        method = snake(name)
        return all(re.search(r"^    (?:static )?[\w:<>, &]+\s"+m+r"\(", text, re.M)
                   for m in (method, method+"_nothrow"))
    patterns = {
        "rust": rf"^    pub fn {snake(name)}\(",
        "zig": rf"^    pub (?:fn {name}\(|const {name} =)",
        "go": rf"^func (?:\(\w+ \*(?:Channel|Device)\) )?{upper}\(",
        "swift": rf"^    public (?:static )?(?:func|var) {name}[( :]",
        "dart": rf"^  (?:static )?[\w<(][\w<>, ?()]*\s(?:get )?{name}[;(]",
        "dotnet": rf"^    public [^;=\n]*?\s{upper}(?:Async)?(?=\s*(?:\(|{{|=>))",
        "jvm": rf"^    (?:@Override )?(?:public |static |default )*[\w<>.\[\], ?]+ {name}\(",
    }
    if sdk == "dotnet" and name == "close" and group == "channel":
        # Channel inherits Stream.Close and implements its virtual disposal hook.
        return ": Stream" in text and "protected override void Dispose(bool disposing)" in text
    if sdk == "arkts":
        from surface import scope, members
        cls = {"root": "ALLBlue", "channel": "ALLBlueChannel", "hid": "ALLBlueHidDevice"}[group]
        return name in members(scope(text, cls))
    if sdk.startswith("ts-"):
        if group == "root":
            anchor = {"ts-miniapp": "function namespace(", "ts-node": "export const ALLBlue:",
                      "ts-web": "export const ALLBlue ="}[sdk]
            indent = 4 if sdk == "ts-miniapp" else 2
        else:
            classes = {"ts-node": "NodeALLBlueChannel", "ts-web": "WebALLBlueChannel",
                       "ts-miniapp": "MiniAppBleChannel"}
            cls = "ALLBlueHidDevice" if group == "hid" else classes[sdk]
            anchor = f"export class {cls} "
            indent = 2
        scope = text.partition(anchor)[2].split("\n}", 1)[0]
        if group == "root" and re.search(rf"^ {{{indent}}}{name},?$", scope, re.M):
            return True  # A shorthand property exports the function under its declared name.
        return re.search(rf"^ {{{indent}}}(?:static )?(?:async )?(?:get )?{name}[( :]", scope, re.M)
    return re.search(patterns[sdk], text, re.M)


def audit(root, schema):
    sys.path.insert(0, str(ROOT / "tests/sdk-contract"))
    sys.path.insert(0, str(ROOT / "arkts/tests"))
    from surface import audit_arkts
    from wire_surface import audit_wire
    from net_surface import audit_net

    issues = []
    for sdk, groups in SOURCES.items():
        for group, files in zip(("root", "channel", "hid"), groups):
            if group == "hid" and sdk == "ts-miniapp" and schema["capabilities"][sdk]["hid"] is False:
                continue
            text = "\n".join(source(root, path) for path in files)
            for name in schema["members"][group]:
                if not available(sdk, group, name, text):
                    issues.append(f"{sdk} {group}.{name}: missing public declaration ({', '.join(files)})")
    return (issues + audit_wire(root, schema["wire"]) + audit_net(root, schema["members"]["net"], source)
            + audit_arkts(root, schema["wire"], source))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    root = parser.parse_args().root
    schema = json.loads((root / "tests/sdk-contract/surface-schema.json").read_text())
    errors = audit(root, schema)
    if errors:
        sys.exit("\n".join(errors))
    print("All SDK surfaces and wire declarations passed.")
