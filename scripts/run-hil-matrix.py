#!/usr/bin/env python3
"""Run the ALLBlue hardware matrix for one bench cell and write both reports."""

import argparse
from importlib import import_module
import json
import math
from pathlib import Path
import platform
import re
import sys
from time import perf_counter


HIL = Path(__file__).resolve().parents[1] / "tests" / "hil-hardware"
sys.path.insert(0, str(HIL))

from scenarios import STAGES, Task


METRICS = (
    "throughput_kib_s", "latency_p50_ms", "latency_p95_ms", "latency_p99_ms",
    "reconnect_cycles", "disconnect_latency_ms", "bytes_written", "fixture_bytes_written",
    "fd_delta", "rss_delta_kib",
)


def positive_int(value):
    number = int(value)
    if number <= 0:
        raise argparse.ArgumentTypeError("must be greater than zero")
    return number


def nonnegative_int(value):
    number = int(value)
    if number < 0:
        raise argparse.ArgumentTypeError("must be zero or greater")
    return number


def positive_seconds(value):
    number = float(value)
    if not math.isfinite(number) or number <= 0:
        raise argparse.ArgumentTypeError("must be finite and greater than zero")
    return number


def json_object(value):
    try:
        result = json.loads(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError(str(error)) from error
    if not isinstance(result, dict):
        raise argparse.ArgumentTypeError("must be a JSON object")
    return result


def argument_vector(value):
    try:
        result = json.loads(value)
    except ValueError as error:
        raise argparse.ArgumentTypeError(str(error)) from error
    if not isinstance(result, list) or not result or not all(isinstance(part, str) and part for part in result):
        raise argparse.ArgumentTypeError("must be a non-empty JSON array of command arguments")
    return result


def parse_args(catalog, argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--simulate-pty", action="store_true", help="use a real Linux PTY instead of hardware")
    parser.add_argument("--transport", choices=sorted({cell["transport"] for cell in catalog["cells"]}))
    parser.add_argument("--chipset", help="chipset name from the matrix catalog")
    parser.add_argument("--platform", choices=catalog["platforms"], help="platform whose SDK is under test")
    parser.add_argument("--arch", help="target architecture when driving a remote SDK")
    parser.add_argument("--device-path", help="OS device path, exact SDK device ID or unique BLE name")
    parser.add_argument("--vid-pid", help="USB VID:PID in hexadecimal; required only when used as a selector")
    parser.add_argument("--endpoint-options", type=json_object, default={}, metavar="JSON")
    parser.add_argument("--fixture-command", type=argument_vector, metavar="JSON")
    parser.add_argument("--adapter", help="platform adapter factory as module:function")
    parser.add_argument("--soak-bytes", type=positive_int, default=10 * 1024 * 1024)
    parser.add_argument("--reconnect-cycles", type=positive_int, default=100)
    parser.add_argument("--io-timeout", type=positive_seconds, default=45)
    parser.add_argument("--disconnect-timeout", type=positive_seconds, default=5)
    parser.add_argument("--stage-timeout", type=positive_seconds, default=1800)
    parser.add_argument("--max-fd-delta", type=nonnegative_int, default=0)
    parser.add_argument("--max-rss-delta-kib", type=nonnegative_int, default=16 * 1024)
    parser.add_argument("--output-json", type=Path, default=Path("hil.json"))
    parser.add_argument("--output-md", type=Path, default=Path("hil.md"))
    options = parser.parse_args(argv)
    host = {"Darwin": "macOS"}.get(platform.system(), platform.system())
    if options.output_json.resolve() == options.output_md.resolve():
        parser.error("JSON and Markdown output paths must differ")
    if options.vid_pid and not re.fullmatch(r"[0-9a-fA-F]{4}:[0-9a-fA-F]{4}", options.vid_pid):
        parser.error("--vid-pid must use four hexadecimal digits per ID (VVVV:PPPP)")
    if options.vid_pid:
        options.vid_pid = options.vid_pid.lower()

    if options.simulate_pty:
        if host != "Linux":
            parser.error("--simulate-pty requires Linux")
        if any((options.transport, options.chipset, options.device_path, options.vid_pid,
                options.fixture_command, options.adapter, options.endpoint_options, options.arch,
                options.platform)):
            parser.error("--simulate-pty cannot be combined with hardware configuration")
        options.transport, options.chipset, options.platform = "serial", "Linux PTY", host
        options.io_timeout = min(options.io_timeout, 2)
        return options

    options.platform = options.platform or host
    cell = next((cell for cell in catalog["cells"] if cell["transport"] == options.transport
                 and options.chipset in cell["chipsets"]), None)
    if cell is None:
        parser.error("select a --transport and --chipset listed together in matrix.json")
    supported = cell.get("chipset_platforms", {}).get(options.chipset, cell["backends"])
    if options.platform not in supported:
        parser.error("the selected chipset has no backend on this platform")
    if options.adapter:
        if not re.fullmatch(r"[\w.]+:[A-Za-z_]\w*", options.adapter):
            parser.error("--adapter must be module:function")
    else:
        if options.platform != host or host not in ("Windows", "macOS", "Linux"):
            parser.error("this platform requires --adapter")
        if not (options.device_path or options.vid_pid):
            parser.error("provide --device-path or --vid-pid")
        if not options.fixture_command:
            parser.error("hardware mode requires --fixture-command for the physical cut and restore")
    return options


def open_bench(options):
    if options.simulate_pty:
        from pty_bench import PtyBench
        return PtyBench()
    if options.adapter:
        module, factory = options.adapter.split(":")
        return getattr(import_module(module), factory)(options)
    from sdk_bench import SdkBench
    return SdkBench(options)


def run(options):
    report = {
        "schema_version": 1,
        "mode": "simulate-pty" if options.simulate_pty else "hardware",
        "os": options.platform,
        "arch": options.arch or platform.machine(),
        "transport": options.transport,
        "chipset": options.chipset,
        "vid_pid": options.vid_pid,
        "status": "fail",
        "requested": {
            "soak_bytes": options.soak_bytes,
            "reconnect_cycles": options.reconnect_cycles,
            "disconnect_timeout_ms": options.disconnect_timeout * 1000,
        },
        **dict.fromkeys(METRICS),
        "stages": {},
    }
    bench = None
    blocked = None
    try:
        bench = Task(open_bench, options).result(options.stage_timeout)
        if bench.platform != options.platform:
            raise ValueError(f"adapter tests {bench.platform}, expected {options.platform}")
        report["arch"] = getattr(bench, "arch", report["arch"])
    except Exception as error:
        blocked = f"bench setup failed: {type(error).__name__}: {error}"
    for scenario in STAGES:
        details = {}
        if blocked:
            report["stages"][scenario.__name__] = {"status": "skipped", "error": blocked}
            continue
        started = perf_counter()
        task = Task(scenario, bench, options, details)
        result = {"status": "pass"}
        try:
            task.result(options.stage_timeout)
        except Exception as error:
            result = {"status": "fail", "error": f"{type(error).__name__}: {error}"}
            if not task.done.is_set():
                blocked = f"{scenario.__name__} exceeded the stage deadline"
        report.update(details)
        result["duration_ms"] = round((perf_counter() - started) * 1000, 3)
        report["stages"][scenario.__name__] = result
        print(f"{scenario.__name__}: {result['status']}", file=sys.stderr, flush=True)
    if bench is not None:
        report["vid_pid"] = bench.vid_pid
    if all(stage["status"] == "pass" for stage in report["stages"].values()):
        report["status"] = "pass"
    return report


def markdown_cell(value):
    if value is None:
        return "—"
    if isinstance(value, (int, float)):
        return str(value)
    # Treat IDs and exception messages as text when uploaded to a job summary.
    replacements = {"&": "&amp;", "<": "&lt;", ">": "&gt;", "|": "&#124;", "`": "&#96;",
                    "[": "&#91;", "]": "&#93;", "*": "&#42;", "_": "&#95;", "\\": "&#92;"}
    return "".join(replacements.get(char, char) for char in " ".join(str(value).splitlines()))


def render_markdown(report):
    rows = ["# ALLBlue hardware compatibility", "", "| Field | Result |", "| --- | --- |"]
    for field in ("mode", "os", "arch", "transport", "chipset", "vid_pid", "status", *METRICS):
        rows.append(f"| `{field}` | {markdown_cell(report[field])} |")
    rows.extend(["", "| Scenario | Status | Duration (ms) | Detail |", "| --- | --- | ---: | --- |"])
    for name, result in report["stages"].items():
        rows.append(f"| {name} | {result['status']} | {markdown_cell(result.get('duration_ms'))}"
                    f" | {markdown_cell(result.get('error'))} |")
    return "\n".join(rows) + "\n"


def main():
    catalog = json.loads((HIL / "matrix.json").read_text(encoding="utf-8"))
    options = parse_args(catalog)
    report = run(options)
    for path, content in (
        (options.output_json, json.dumps(report, indent=2, allow_nan=False) + "\n"),
        (options.output_md, render_markdown(report)),
    ):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")
    print(f"{report['status']}: {options.output_json}, {options.output_md}", flush=True)
    return 0 if report["status"] == "pass" else 1


if __name__ == "__main__":
    sys.exit(main())
