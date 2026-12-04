"""Read enum declarations, including implicit discriminants and shared ABI imports."""
import ast
import re
from functools import lru_cache


def key(name):
    value = name.replace("_", "").replace("-", "").lower()
    return {"defaultmode": "default", "invalidargument": "invalidarg",
            "internalerror": "internal"}.get(value, value)


def entries(body):
    body = re.sub(r"#\[.*?\]|\bcase\s+|`", "", body.replace("\n        case ", ","))
    result = {}
    last = -1
    for part in body.split(";", 1)[0].split(","):
        if not part.strip():
            continue
        token = re.fullmatch(r'\s*["\']?([\w-]+)["\']?\s*(?:(?:=|:|\()\s*(-?\d+)\)?)?\s*', part)
        if not token:
            raise ValueError(f"unrecognized enum entry {part.strip()!r}")
        name, number = token.groups()
        last = last + 1 if number is None else int(number)
        result[key(name)] = last
    return result


def numeric_pairs(text, pattern):
    return {key(name): int(value) for name, value in re.findall(pattern, text)}


def audit_wire(root, wire):
    failures = []

    @lru_cache(maxsize=None)
    def read(path):
        return re.sub(r"/\*[\s\S]*?\*/|//[^\n]*", " ", (root / path).read_text())

    def check(path, group, parsed, ok=True):
        for name, value in wire[group].items():
            if name == "Ok" and not ok:
                continue
            actual = parsed.get(key(name))
            if actual != value:
                failures.append(f"{path}: {group}.{name} expected {value}, got {actual!r}")

    def enum(path, group, name=None):
        name = name or group
        text = read(path)
        # Zig uses Name = enum(i32); the other languages use enum Name.
        pattern = rf"(?:\benum (?:class )?{name}\b[^{{]*|\b{name} = enum\(\w+\)\s*)\{{([^}}]*)\}}"
        found = re.search(pattern, text)
        try:
            values = entries(found[1]) if found else {}
        except ValueError as exc:
            failures.append(f"{path}: {group}: {exc}")
            values = {}
        check(path, group, values, ok=False)

    prefixes = {"WriteMode": "WRITE_", "BleProfile": "BLE_PROFILE_", "Transport": "TRANSPORT_",
                "ConnectionState": "STATE_", "HidBusType": "BUS_", "Status": "(?:ERR_)?"}

    def abi(path, groups, prefix):
        for group in groups:
            pattern = rf"\b{prefix}{prefixes[group]}([A-Z_0-9]+)\s*=\s*(-?\d+)\b"
            check(path, group, numeric_pairs(read(path), pattern))

    for base in ("c/include/allblue/", "go/internal/ffi/include/allblue/"):
        abi(base+"allblue.h", ("WriteMode", "BleProfile", "Transport", "ConnectionState", "Status"), "ALLBLUE_")
        abi(base+"allblue_hid.h", ("HidBusType", "Status"), "ALLBLUE_HID_")
    abi("python/allblue-hid/src/allblue_hid/_cdefs.py", ("HidBusType", "Status"), "ALLBLUE_HID_")

    for group, header in [("Transport", "discovery"), ("ConnectionState", "watch"), ("BleProfile", "endpoint")]:
        enum("c/include/allblue/detail/"+header+".hpp", group)
    for group, header in [("Status", "error"), ("WriteMode", "flow")]:
        path = "c/include/allblue/detail/"+header+".hpp"
        refs = dict(re.findall(r"(\w+)\s*=\s*(ALLBLUE_\w+)", read(path)))
        constants = dict(re.findall(r"(ALLBLUE_\w+)\s*=\s*(-?\d+)", read("c/include/allblue/allblue.h")))
        check(path, group, {key(name):int(constants[ref]) for name, ref in refs.items() if ref in constants})

    rust = "rust/crates/"
    for group, file, name in [
        ("WriteMode", "allblue-core/src/flow_control.rs", "WriteMode"),
        ("Status", "allblue-core/src/error.rs", "ErrorCode"),
        ("Transport", "allblue-core/src/device.rs", "Transport"),
        ("ConnectionState", "allblue-core/src/state.rs", "ConnectionState"),
        ("BleProfile", "allblue-ble/src/config.rs", "BleProfile"),
        ("Status", "allblue-hid/src/info.rs", "HidErrorCode"),
        ("HidBusType", "allblue-hid/src/info.rs", "HidBusType"),
    ]:
        enum(rust+file, group, name)

    dart = "dart/packages/allblue_core/lib/src/"
    for group, file, name in [("WriteMode", "write_mode", "WriteMode"), ("BleProfile", "options", "BleProfile"),
                              ("Status", "exception", "ErrorCode"), ("Transport", "transport", "Transport"),
                              ("ConnectionState", "connection_state", "ConnectionState")]:
        enum(dart+file+".dart", group, name)
    enum("dart/packages/allblue_hid/lib/src/hid_info.dart", "HidBusType")
    cs = "dotnet/src/ALLBlue/"
    for group in ("WriteMode", "Transport", "ConnectionState"):
        enum(cs+"ALLBlueDevice.cs", group)
    enum(cs+"Endpoints/Endpoint.cs", "BleProfile")
    enum(cs+"Exceptions/ALLBlueException.cs", "Status", "ErrorCode")
    enum("dotnet/src/ALLBlue.Hid/ALLBlueHidInfo.cs", "HidBusType", "HidBus")
    swift = "swift/Sources/ALLBlue/"
    jvm = "jvm/allblue-api/src/main/java/io/allblue/core/"
    for group in ("WriteMode", "BleProfile", "Transport", "ConnectionState"):
        enum(swift+"Endpoints.swift", group)
        enum(jvm+group+".java", group)
        enum("zig/src/types.zig", group)
    enum(swift+"Errors.swift", "Status", "Code")
    enum("swift/Sources/ALLBlueHid/HidTypes.swift", "HidBusType", "HidBus")

    for group in ("Status", "WriteMode", "BleProfile", "Transport", "ConnectionState"):
        path = "python/allblue/src/allblue/" + ("errors.py" if group == "Status" else "types.py")
        name = "StatusCode" if group == "Status" else group
        values = {key(stmt.targets[0].id): ast.literal_eval(stmt.value)
                  for node in ast.parse(read(path)).body if isinstance(node, ast.ClassDef) and node.name == name
                  for stmt in node.body if isinstance(stmt, ast.Assign)}
        check(path, group, values, ok=group == "Status")

    for path, group, name in [("flow", "WriteMode", "writeModes"), ("flow", "BleProfile", "bleProfiles"),
                              ("device", "Transport", "transports")]:
        path = "ts/packages/core/src/"+path+".ts"
        match = re.search(rf"export const {name} = \{{([^}}]+)\}}", read(path))
        check(path, group, entries(match[1]) if match else {})
    path = "ts/packages/node/src/channel.ts"
    match = re.search(r"const states: ConnectionState\[\] = \[([^\]]+)\]", read(path))
    check(path, "ConnectionState", entries(match[1]) if match else {})

    # Resolve public named status constants before comparing exception constructors.
    path = "ts/packages/core/src/errors.ts"
    text = read(path)
    constants = dict(re.findall(r"\b([A-Z_]+): (-?\d+)", text))
    text = re.sub(r"ErrorCode\.(\w+)", lambda m: constants.get(m[1], m[0]), text)
    check(path, "Status", numeric_pairs(text, r"class (\w+)Error extends ALLBlueError\s*\{\s*"
        r"(?:readonly code = -?\d+;\s*)?constructor\([^)]*\)\s*\{ super\((-?\d+),"), ok=False)
    path = jvm+"ALLBlueException.java"
    constants = dict(re.findall(r"public static final int (\w+) = (-?\d+);", read(jvm+"ErrorCode.java")))
    text = re.sub(r"ErrorCode\.(\w+)", lambda m: constants.get(m[1], m[0]), read(path))
    check(path, "Status", {key(name): int(value) for value, name in re.findall(
        r"case (-?\d+): return new (\w+)\(message\)", text)}, ok=False)
    check(path, "Status", numeric_pairs(text, r"public (\w+)\(String message\) \{ super\((-?\d+),"), ok=False)

    path = "ts/packages/hid/src/hid_types.ts"
    match = re.search(r"const BUS_TYPES: readonly HidBusType\[\] = \[([^\]]+)\]", read(path))
    check(path, "HidBusType", entries(match[1]) if match else {})

    # Go uses iota and aliases imported from the shared model.
    for path, group, prefix in [("go/channel.go","WriteMode","Write"), ("go/channel.go","ConnectionState","State"),
                                ("go/internal/model/ble.go","BleProfile","Profile")]:
        text = read(path)
        values = {}
        for body in re.findall(r"const \(\s*(.*?)\n\)", text, re.S):
            for index, line in enumerate(body.splitlines()):
                match = re.fullmatch(rf"\s*{prefix}(\w+)(?:\s+\w+\s*=\s*(iota|\d+))?\s*", line)
                if match:
                    name, value = match.groups()
                    values[key(name)] = index if value in (None, "iota") else int(value)
        if group == "BleProfile":
            path = "go/ble/endpoint.go"
            aliases = re.findall(r"^\s*Profile(\w+)\s*=\s*model\.Profile(\w+)\s*$", read(path), re.M)
            values = {key(public): values[key(model)] for public, model in aliases if key(model) in values}
        check(path, group, values)
    path = "go/internal/model/errors.go"
    value = wire["Status"]["Cancelled"]
    if (not re.search(rf"ErrorCodeCancelled\s+int32 = {value}\b", read(path)) or
            not re.search(r"case ErrorCodeCancelled:\s*return context\.Canceled", read(path))):
        failures.append(f"{path}: Status.Cancelled expected {value} wrapping context.Canceled")
    for name, number in wire["Status"].items():
        if -8 <= number < 0 and not re.search(rf"case {number}:\s*return Err{name}\b", read(path)):
            failures.append(f"{path}: Status.{name} expected case {number}")
    # Io and Internal retain the numeric code on Go's generic model.Error.
    for path in ["go/internal/ffi/channel.go", "go/internal/ffi/hid/device.go"]:
        if not re.search(r"model\.Error\{Code: int32\(code\)", read(path)):
            failures.append(f"{path}: missing native status on model.Error")
    path = "go/discovery.go"
    model = read("go/internal/model/types.go")
    match = re.search(r"const \(\s*Ble Transport = iota \+ 1(.*?)\)", model, re.S)
    values = {key(v): i for i,v in enumerate(["Ble", *match[1].split()], start=1)} if match else {}
    parsed = {}
    for name, expr in re.findall(r"Transport(\w+)\s+(?:Transport\s+)?= (\S+)", read(path)):
        if expr.isdecimal():
            parsed[key(name)] = int(expr)
        elif expr.startswith("model."):
            parsed[key(name)] = values.get(key(expr[6:]))
    check(path, "Transport", parsed)
    path = "zig/src/error.zig"
    zig = read(path)
    local_values = dict(re.findall(r"const (\w+): i32 = (-?\d+);", zig))
    zig = re.sub(r"\b(\w+) (?==>)", lambda m: local_values.get(m[1], m[1]) + " ", zig)
    for name in wire["Status"]:
        if name == "Ok":
            pattern = r"c\.ALLBLUE_OK\s*=>\s*\{\}"
        else:
            c_name = re.sub(r"(?<=[a-z])(?=[A-Z])", "_", name).upper()
            pattern = rf"(?:c\.ALLBLUE_ERR_{c_name}|(?<![\w-]){wire['Status'][name]})\s*=>\s*error\.{name}\b"
        if not re.search(pattern, zig):
            failures.append(f"{path}: Status.{name} mapping missing")
    return failures
