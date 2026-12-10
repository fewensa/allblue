"""Compare the ArkTS public declarations and wire values with ALLBlue's SDKs."""
import re

from wire_surface import entries, key

ARKTS = "arkts/src/main/ets/"
CORE = "ts/packages/core/src/"
HID = "ts/packages/hid/src/hid_types.ts"

# Read option fields from their canonical declarations. Representation-only
# differences (browser handles, callback types, public streams) use ArkTS types.
OPTIONS = {
    "Options": {
        CORE + "channel.ts": ("SignalOptions", "ClassicDiscoveryOptions", "DeviceOptions", "ReadOptions",
                              "WriteOptions", "WriteReportOptions", "WatchOptions"),
        CORE + "access.ts": ("AccessOptions",),
        CORE + "open-retry.ts": ("OpenOptions", "OpenRetry"),
        CORE + "endpoints.ts": ("BleEndpoint", "ClassicEndpoint", "UsbEndpoint", "SerialEndpoint"),
        CORE + "ble-channel.ts": ("GattReadOptions", "BleMtu"),
        CORE + "flow.ts": ("FlowDecision", "CustomFlowConfig"),
        CORE + "ble-profile.ts": ("BleUuidMatch", "BleProfileCandidate", "BleProfileInfo"),
    },
    "NetTypes": {
        CORE + "net.ts": ("NetworkBinding", "NetInterface", "NetInfo", "ProcessNetworkLease", "TcpKeepalive",
                          "TcpEndpoint", "UdpEndpoint", "NetDetail", "NetDevice", "UdpProbeSpec",
                          "NetDiscoveryOptions", "WifiAccessPoint", "WifiHotspotInfo", "WifiHotspotConfig",
                          "WifiHotspotSession"),
    },
    "AccessTypes": {CORE + "access.ts": ("PairingOptions",)},
    "HidTypes": {
        HID: ("ALLBlueHidInfo", "HidInputReport", "HidWriteReport", "HidWriteReportOptions", "HidSignalOptions",
              "HidDiscoverOptions", "HidOpenOptions", "HidReadOptions", "HidWatchOptions"),
    },
    "ChannelTypes": {CORE + "channel.ts": ("DisconnectReason", "WriteReport", "Packet")},
}
PUBLIC_CLASSES = {
    "ALLBlue": {"ALLBlue": ("openBle", "openClassic", "openUsb", "openSerial", "openNet", "access", "watch",
                           "accessStatus", "requestAccess", "supportedTransports", "supportsTransport",
                           "isDiscovering", "watchDiscoveryState", "ble", "classic", "net"),
                "BleAccess": ("adapterState", "watchAdapterState"),
                "ClassicAccessories": ("showAccessoryPicker", "watchAccessories")},
    "Discovery": {"DiscoveryWatcher": ("stream", "listen", "close")},
    "Channel": {"ALLBlueChannel": ("disconnectReason", "netInfo", "writable", "writeReport", "cancelWrites",
                                   "watchPackets"),
                "BleChannel": ("readCharacteristic", "writeCharacteristic", "writeCharacteristicReport", "profileInfo", "mtu", "watchMtu")},
    "HidDevice": {"ALLBlueHidDevice": ("writeReport", "cancelWrites", "isDiscovering", "watchDiscoveryState",
                                       "openCustomLoopback")},
    "Network": {"ProcessNetworkBinding": ("acquire",), "NetAccess": ("interfaces",),
                "WifiHotspot": ("scan", "currentNetwork", "connect", "cancelConnect")},
    "AccessTypes": {"AccessRequest": ("discover", "open", "select", "pair", "localNetwork")},
}
PUBLIC_LITERALS = {
    CORE + "channel.ts": ("ConnectionState", "DisconnectKind", "WriteOutcome", "WriteConfirmation", "PacketKind"),
    CORE + "access.ts": ("AccessStatus",),
    CORE + "device.ts": ("BleAdapterState",),
    CORE + "endpoints.ts": ("BleServiceSelectionOrder", "ZeroLengthInPolicy", "OverflowPolicy"),
    CORE + "net.ts": ("NetProtocol", "WifiBand", "WifiHotspotState"),
    HID: ("HidBusType",),
}
WIRE_TABLES = {
    "ConnectionState": ("states", "ConnectionState"),
    "DisconnectKind": ("disconnectKinds", None),
    "HidBusType": ("hidBuses", "HidBusType"),
    "AccessStatus": ("accessStatuses", None),
    "WriteOutcome": ("outcomes", None),
    "WriteConfirmation": ("confirmations", None),
}


def scope(text, name):
    """Read the balanced body of a top-level class or interface."""
    match = re.search(rf"^(?:export )?(?:class|interface) {name}\b[^\n{{]*\{{", text, re.M)
    if not match:
        return ""
    start = match.end()
    level = 1
    for end in range(start, len(text)):
        if text[end] == "{":
            level += 1
        elif text[end] == "}":
            level -= 1
        if level == 0:
            return text[start:end]
    return ""


def members(text):
    # Inner object types describe a property's value, not this type's fields.
    top_level = []
    level = 0
    for char in text:
        if char == "{":
            level += 1
        if level == 0:
            top_level.append(char)
        if char == "}":
            level -= 1
    return {name: bool(optional) for name, optional in re.findall(
        r"(?:^|;|\n)\s*(?:(?:static|readonly|async|get)\s+)*(\w+)(\?)?\s*(?=[:(])", "".join(top_level))}


def literal_values(text, name):
    match = re.search(rf"^export type {name}\s*=([^;]+);", text, re.M)
    return quoted_values(match[1]) if match else []


def enum_values(text, name):
    match = re.search(rf"^export enum {name}\s*{{([^}}]+)}}", text, re.M)
    return dict(re.findall(r"(\w+)\s*=\s*['\"]([\w.\d-]+)['\"]", match[1])) if match else {}


def quoted_values(text):
    return re.findall(r"['\"]([\w.\d-]+)['\"]", text)


def explicit_exports(text):
    return {name.strip() for group in re.findall(r"^export \{([^}]+)\} from", text, re.M)
            for name in group.split(",")}


def audit_arkts(root, wire, source):
    issues = []

    def require(condition, note):
        if not condition:
            issues.append("arkts " + note)

    modules = {path.stem: source(root, str(path.relative_to(root)))
               for path in (root / ARKTS).glob("*.ets")}
    public = modules.get("Public", "")
    exported = explicit_exports(public)
    for name in re.findall(r"^export \* from '\./(\w+)';", public, re.M):
        exported.update(re.findall(r"^export (?:class|interface|type|function|enum) (\w+)", modules[name], re.M))

    for entry, sdk in (("index.ets", "src/main/ets/Public"), ("index.d.ts", "types/Public")):
        require(f"export * from './{sdk}';" in source(root, "arkts/" + entry),
                entry + ": missing public SDK re-export")
    host = source(root, "arkts/Host.ets")
    for name in ("initialize", "install", "setUiAbilityContext", "clearUiAbilityContext"):
        require(name in members(scope(host, "AllblueOhosHost")), f"AllblueOhosHost.{name}: missing public declaration")

    for module, canonical in OPTIONS.items():
        for path, names in canonical.items():
            reference = source(root, path)
            for name in names:
                actual = members(scope(modules[module], name))
                require(name in exported and scope(modules[module], name) != "",
                        f"{name}: declaration missing from the public package")
                for field, optional in members(scope(reference, name)).items():
                    require(actual.get(field) == optional, f"{name}.{field}: missing or changed optionality")
    for module, classes in PUBLIC_CLASSES.items():
        for name, expected in classes.items():
            actual = members(scope(modules[module], name))
            require(name in exported, f"{name}: missing public export")
            for member in expected:
                require(member in actual, f"{name}.{member}: missing public declaration")
    for path, names in PUBLIC_LITERALS.items():
        reference = source(root, path)
        for name in names:
            actual = [value for text in modules.values() for value in enum_values(text, name).values()]
            require(name in exported and actual == literal_values(reference, name),
                    f"{name}: string discriminants differ from {path}")

    wire_source = modules["Wire"]
    for group, path, table in (("Transport", "device.ts", "transports"),
                               ("WriteMode", "flow.ts", "writeModes"), ("BleProfile", "flow.ts", "bleProfiles")):
        canonical = source(root, CORE + path)
        constants = re.search(rf"^export const {table} = \{{([^}}]+)\}}", canonical, re.M)
        names = re.findall(r"([\w-]+)['\"]?\s*:", constants[1]) if constants else []
        require(list(enum_values(wire_source, group).values()) == names, f"{group}: string values differ")
        match = re.search(rf"^export enum {group}Code \{{([^}}]+)\}}", wire_source, re.M)
        actual = entries(match[1]) if match else {}
        require(actual == {key(name): code for name, code in wire[group].items()}, f"{group}: wire values differ")

    c = source(root, "c/include/allblue/allblue.h")
    dart = source(root, "dart/packages/allblue_core/lib/src/channel.dart")
    disconnect = dart.partition("enum DisconnectKind {")[2].partition("}")[0]
    require(list(enum_values(wire_source, "DisconnectKind").values()) == [name.strip() for name in disconnect.split(",") if name.strip()],
            "DisconnectKind: Dart declarations differ")

    header_tables = {}
    for kind, enum, prefix in (("DisconnectKind", "disconnect_kind", "DISCONNECT"),
                                ("AccessStatus", "access_state", "ACCESS"),
                                ("WriteOutcome", "write_outcome", "WRITE"),
                                ("WriteConfirmation", "write_confirmation", "WRITE")):
        body = c.partition(f"enum allblue_{enum}_t {{")[2].partition("}")[0]
        values = re.findall(rf"\bALLBLUE_{prefix}_([A-Z_]+)\s*=\s*(\d+)", body)
        header_tables[kind] = {key(name): int(code) for name, code in values}

    for name, (table, schema_name) in WIRE_TABLES.items():
        match = re.search(rf"^const {table}: [^=]+ = \[([^\]]+)\]", wire_source, re.M)
        literals = enum_values(wire_source, name)
        selectors = re.findall(rf"undefined|{name}\.(\w+)", match[1]) if match else []
        actual = {key(literals.get(value, value) or "None"): code for code, value in enumerate(selectors)}
        if schema_name:
            expected = {key(value): code for value, code in wire[schema_name].items()}
        elif name in header_tables:
            expected = header_tables[name]
        else:
            expected = {key(value): code for code, value in enumerate(
                literal_values(source(root, CORE + "channel.ts"), name))}
        require(actual == expected, f"{name}: native mapping differs")

    status = {key(name): code for name, code in re.findall(
        r"static readonly ([A-Z_]+): number = (-?\d+);", scope(wire_source, "ErrorCode"))}
    require({name: int(code) for name, code in status.items()} ==
            {key(name): code for name, code in wire["Status"].items()}, "ErrorCode: native status values differ")
    for klass, group, prefix in (("ALLBlueError", CORE + "errors.ts", ""), ("ALLBlueHidError", HID, "Hid")):
        names = re.findall(rf"^export class (\w+) extends {klass}\b", source(root, group), re.M)
        for name in names:
            code = wire["Status"].get(name.removeprefix(prefix).removesuffix("Error"))
            if name == prefix + "InvalidArgumentError":
                code = wire["Status"]["InvalidArg"]
            if name == "CancelledError":
                expected = "ErrorCode.CANCELLED"
            else:
                expected = str(code)
            require(name in exported and f"super({expected}, message," in scope(modules["Errors"], name),
                    f"{name}: missing or incorrect native error code")
    return issues
