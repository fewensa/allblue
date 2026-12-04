#!/usr/bin/env python3
"""Validate the canonical suites and emit an ASCII transcript and manifest."""
import argparse
import json
import re
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1] / "tests/sdk-contract"
SUITES = ("01_broadcast_tee", "02_flow_control", "03_timeouts_cancel_lifecycle",
          "04_error_mapping", "05_hid_reports", "06_net_transport")
MODES = {"default": 0, "single_packet": 1, "chunked": 2, "ivt_ff03": 3, "custom_flow": 1000}

NETWORK_CASES = {
    "open_access_tcp": {"assert_access_unsupported", "assert_write", "assert_read_exact"},
    "open_tcp": {"assert_write", "assert_read_exact", "assert_read_status", "delay_read", "assert_burst"},
    "open_udp": {"assert_write", "assert_datagram", "write_counting_datagram", "assert_counting_datagram"},
    "open_probe": {"assert_probe_response"},
    "open_mdns": {"assert_dns_sd"},
}
RADIO_CASES = {
    "desktop_radio": {"assert_wifi_ap", "assert_wifi_current", "assert_wifi_cancel"},
    "extended_security": {"assert_wifi_ap"},
    "miniapp_radio": {"assert_miniapp_radio"},
    "web_scan": {"assert_scan_unsupported"},
}


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key {key}")
        result[key] = value
    return result


def read(path):
    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)


def validate(value, rule, defs, where):
    def require(ok):
        if not ok:
            raise ValueError(f"{where}: invalid {value!r} for {rule}")

    if "$ref" in rule:
        return validate(value, defs[rule["$ref"].split("/")[-1]], defs, where)
    if "oneOf" in rule:
        op = value.get("op") if isinstance(value, dict) else None
        for option in rule["oneOf"]:
            if option["properties"]["op"]["const"] == op:
                return validate(value, option, defs, where)
        raise ValueError(f"{where}: unknown operation {op!r}")
    if "enum" in rule:
        require(value in rule["enum"])
    elif "const" in rule:
        require(value == rule["const"])
    elif rule["type"] == "object":
        require(type(value) is dict and set(rule["required"]) <= value.keys() <= rule["properties"].keys())
        for key in value:
            validate(value[key], rule["properties"][key], defs, f"{where}.{key}")
    elif rule["type"] == "array":
        require(type(value) is list and len(value) >= rule["minItems"])
        for index, item in enumerate(value):
            validate(item, rule["items"], defs, f"{where}[{index}]")
    elif rule["type"] == "integer":
        require(type(value) is int and rule["minimum"] <= value <= rule["maximum"])
    elif rule["type"] == "string":
        require(type(value) is str and re.fullmatch(rule["pattern"], value)
                and len(value) <= rule.get("maxLength", len(value)))
    else:
        raise ValueError(f"unsupported schema at {where}")


def compile_vectors(vectors, output):
    schema = read(ROOT / "vector-schema.json")
    choices = schema["properties"]["cases"]["items"]["properties"]["steps"]["items"]["oneOf"]
    fields = {rule["properties"]["op"]["const"]: rule["required"][1:] for rule in choices}
    files = sorted(vectors.glob("*.json"))
    missing = set(SUITES) - {path.stem for path in files}
    if missing:
        raise ValueError(f"missing suites: {sorted(missing)}")
    manifest = {}
    lines = []
    for path in files:
        suite = read(path)
        validate(suite, schema, schema["$defs"], path.name)
        for case in suite["cases"]:
            ident = case["id"]
            steps = case["steps"]
            first = steps[0]["op"]
            capability = case.get("requires_capability")
            if first not in (*NETWORK_CASES, "open_radio", "open_hid", "open_channel", "open_channel_without_ff03"):
                raise ValueError(f"{ident}: first step must open the device")
            network_capability = "peer_access" if first == "open_access_tcp" else "native_net"
            if ((first in NETWORK_CASES) != (capability in ("native_net", "peer_access"))
                    or (first in NETWORK_CASES and capability != network_capability)):
                raise ValueError(f"{ident}: network case must declare {network_capability}")
            if (first == "open_radio") != (capability in RADIO_CASES):
                raise ValueError(f"{ident}: radio cases must declare a radio capability")
            if (first == "open_hid") != (case.get("requires_capability") == "hid"):
                raise ValueError(f"{ident}: HID case must declare the hid capability")
            for step in steps[1:]:
                op = step["op"]
                if first in NETWORK_CASES and op not in NETWORK_CASES[first]:
                    raise ValueError(f"{ident}: {op} cannot run on {first}")
                if first == "open_radio" and op not in RADIO_CASES[capability]:
                    raise ValueError(f"{ident}: {op} cannot run with {capability}")
                if op.startswith("open_"):
                    raise ValueError(f"{ident}: duplicate open")
                hid_op = op.startswith(("hid_", "assert_hid_", "assert_input", "assert_feature")) or op in {
                    "assert_output", "peer_input"}
                if hid_op != (first == "open_hid") and op != "assert_elapsed":
                    raise ValueError(f"{ident}: {op} cannot run on {first}")
                if op == "assert_cancel_pending" and case.get("requires_capability") != "operation_cancel":
                    raise ValueError(f"{ident}: cancellation case must declare operation_cancel")
            # Lower a large deterministic burst to bounded reads accepted by every SDK.
            expanded = []
            for step in steps:
                if step["op"] == "assert_burst":
                    for offset in range(0, step["length"], 2048):
                        end = min(offset + 2048, step["length"])
                        data = bytes((i ^ (i >> 8) ^ (i >> 16)) & 255 for i in range(offset, end))
                        expanded.append(dict(op="assert_read_exact", length=len(data),
                                             timeout_ms=3000, expect_hex=data.hex()))
                elif step["op"] == "assert_watch_burst":
                    # Drain each frame before sending the next to isolate an idle
                    # pull ring from subscriber queue overflow on fast producers.
                    for offset in range(0, step["length"], 64):
                        end = min(offset + 64, step["length"])
                        data = bytes((i ^ (i >> 8)) & 255 for i in range(offset, end)).hex()
                        expanded.append(dict(op="peer_push_rx", hex=data))
                        expanded.append(dict(op="assert_watch_next", id=step["id"], expect_hex=data))
                elif step["op"] in ("write_counting_datagram", "assert_counting_datagram"):
                    payload = bytes(i % 251 for i in range(step["length"])).hex()
                    if step["op"] == "write_counting_datagram":
                        expanded.append(dict(op="assert_write", hex=payload, status=0))
                    else:
                        expanded.append(dict(op="assert_datagram", hex=payload))
                else:
                    expanded.append(step)
            steps = expanded
            count = sum(step["op"].startswith("assert_") for step in steps)
            if not count or ident in manifest:
                raise ValueError(f"{ident}: duplicate case or zero assertions")
            manifest[ident] = {"expected_assertions": count,
                               "requires_capability": case.get("requires_capability")}
            lines.append(f"CASE {ident} {count}")
            for step in steps:
                op = step["op"]
                args = [MODES[step[k]] if k == "write_mode" else step[k] for k in fields[op]]
                lines.append(" ".join([op.upper(), *(str(v) if v != "" else "-" for v in args)]))
            lines.append("END_CASE")
    output.mkdir(parents=True, exist_ok=True)
    (output / "contract.vec").write_bytes(("\n".join(lines) + "\n").encode("ascii"))
    (output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="ascii")
    return manifest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--vectors", type=Path, default=ROOT / "vectors")
    parser.add_argument("--output", type=Path, help="Keep the compiled transcript and manifest in this directory.")
    args = parser.parse_args()
    try:
        if args.output:
            cases = compile_vectors(args.vectors, args.output)
        else:
            with tempfile.TemporaryDirectory() as output:
                cases = compile_vectors(args.vectors, Path(output))
    except (ValueError, OSError) as exc:
        parser.exit(1, f"{exc}\n")
    print(f"Compiled {len(cases)} contract cases.")
