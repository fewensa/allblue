"""Audit the public network declarations and language-specific spellings."""
import re

# Files declaring types or explicitly exporting the public binding.
FILES = {
    "rust": ["rust/crates/allblue-net/src/config.rs", "rust/crates/allblue-net/src/hotspot/types.rs",
             "rust/crates/allblue-core/src/device.rs"],
    "c": ["c/include/allblue/allblue.h", "c/include/allblue/detail/abi_types.h"],
    "cpp": ["c/include/allblue/detail/" + name + ".hpp" for name in ("net_endpoint", "net_discovery", "wifi_hotspot")],
    "go": ["go/net/endpoint.go"],
    "python": ["python/allblue/src/allblue/" + name + ".py" for name in ("net_types", "hotspot")],
    "zig": ["zig/src/root.zig"],
    "dart": ["dart/packages/allblue_net/lib/allblue_net.dart"],
    "ts": ["ts/packages/core/src/net.ts", "ts/packages/node/src/hotspot.ts"],
    "ts-miniapp": ["ts/packages/miniapp/src/index.ts"],
    "jvm": ["jvm/allblue-api/src/main/java/io/allblue/core/" + name + ".java"
            for name in ("endpoint/TcpEndpoint", "endpoint/UdpEndpoint", "NetDetail", "NetDiscoveryOptions")]
           + ["jvm/allblue-java/src/main/java/io/allblue/java/WifiHotspot.java"],
    "dotnet": ["dotnet/src/ALLBlue/" + name + ".cs" for name in ("Endpoints/NetEndpoints", "NetModels", "WifiHotspot")],
    "swift": ["swift/Sources/ALLBlue/" + name + ".swift" for name in ("NetEndpoints", "NetDiscovery", "WifiHotspot")],
}

DECLARATIONS = {
    "rust": r"^pub struct {}\b", "cpp": r"^(?:struct|class) {}\b",
    "go": r"^type {} = allblue\.{}\b", "python": r"^class {}\b", "zig": r"^pub const {} =",
    "ts": r"^export (?:interface|const) {}\b", "jvm": r"^public final class {}\b",
    "dotnet": r"^public (?:sealed |static |unsafe )*(?:class|record) {}\b",
    "swift": r"^public (?:struct|enum) {}\b",
}


def audit_net(root, members, source):
    issues = []
    for sdk, paths in FILES.items():
        text = "\n".join(source(root, path) for path in paths)
        if sdk == "ts-miniapp":
            text = " ".join(re.findall(r"^export (?:type )?\{([^}]+)\} from", text, re.M))
        if sdk == "dart":
            text = text.partition("show")[2].partition(";")[0]
        for name in members:
            public = name
            if sdk in ("rust", "cpp") and name == "NetDiscoveryOptions":
                public = "NetDiscoveryConfig"
            if sdk == "c":
                stem = re.sub(r"(?<=[a-z])(?=[A-Z])", "_", name).lower()
                patterns = [rf"^typedef struct allblue_{stem}_t\b"]
                if name == "WifiHotspot":
                    patterns = [rf"^allblue_status_t allblue_wifi_{op}\("
                                for op in ("scan", "current", "connect", "session_close")]
            elif sdk in ("ts-miniapp", "dart"):
                if sdk == "ts-miniapp" and name == "WifiHotspot":
                    public = "MiniAppWifiHotspot"
                patterns = [rf"\b{public}\b"]
            else:
                patterns = [DECLARATIONS[sdk].format(public, public)]
            if not all(re.search(pattern, text, re.M) for pattern in patterns):
                issues.append(f"{sdk} net.{name}: missing public declaration")
    return issues
