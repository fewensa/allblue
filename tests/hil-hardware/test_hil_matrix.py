#!/usr/bin/env python3
"""Exercise all four bench stages with Linux PTYs and test failure detection."""

from dataclasses import replace
from io import BytesIO
import json
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest

from scenarios import DeadlineExceeded, HEADER, Task, check_frame, disconnect, make_frame, reconnect, transfer


HIL = Path(__file__).resolve().parent
RUNNER = HIL.parents[1] / "scripts" / "run-hil-matrix.py"


class FramingTests(unittest.TestCase):
    def test_control_bytes_and_crc(self):
        frame = make_frame(1, 256)
        self.assertEqual(frame[HEADER.size:], bytes(range(256)))
        corrupted = frame[:-1] + bytes([frame[-1] ^ 1])
        with self.assertRaisesRegex(AssertionError, "CRC-32 mismatch"):
            check_frame(BytesIO(corrupted).read, frame)
        with self.assertRaisesRegex(AssertionError, "unexpected frame header"):
            check_frame(BytesIO(make_frame(0, 256)).read, frame)

    def test_blocked_task_has_a_deadline(self):
        from threading import Event

        stop = Event()
        task = Task(stop.wait)
        try:
            with self.assertRaisesRegex(DeadlineExceeded, "did not wake"):
                task.result(0.01)
        finally:
            stop.set()
            task.result(1)

    def test_catalog_declares_supported_chipsets_and_platforms(self):
        catalog = json.loads((HIL / "matrix.json").read_text())
        self.assertEqual(catalog["scenarios"], ["integrity", "disconnect", "reconnect", "soak"])
        self.assertEqual(
            {name for cell in catalog["cells"] for name in cell["backends"]},
            {"Windows", "macOS", "Linux", "Android", "iOS", "Web"},
        )
        self.assertEqual(
            {cell["transport"] for cell in catalog["cells"]},
            {"serial", "cdc-acm", "ble", "usb", "classic"},
        )


@unittest.skipUnless(platform.system() == "Linux", "requires Linux PTYs")
class PtyBenchTests(unittest.TestCase):
    def test_all_stages_and_report_schema(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            json_path = output / "report.json"
            md_path = output / "report.md"
            result = subprocess.run(
                [sys.executable, str(RUNNER), "--simulate-pty", "--output-json", str(json_path),
                 "--output-md", str(md_path)],
                capture_output=True, text=True, timeout=12,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads(json_path.read_text(encoding="utf-8"))
            markdown = md_path.read_text(encoding="utf-8")
        self.assertEqual(report["schema_version"], 1)
        self.assertEqual(report["mode"], "simulate-pty")
        self.assertEqual(report["status"], "pass")
        self.assertEqual(report["os"], "Linux")
        self.assertTrue(report["arch"])
        self.assertEqual(report["transport"], "serial")
        self.assertEqual(report["chipset"], "Linux PTY")
        self.assertIsNone(report["vid_pid"])
        self.assertEqual(
            {name: stage["status"] for name, stage in report["stages"].items()},
            dict.fromkeys(("integrity", "disconnect", "reconnect", "soak"), "pass"),
        )
        self.assertGreaterEqual(report["integrity_payload_bytes"], 256 * 1024)
        self.assertEqual(report["bytes_written"], 256)
        self.assertEqual(report["fixture_bytes_written"], 256)
        for key in ("disconnect_latency_ms", "disconnect_read_latency_ms", "disconnect_write_latency_ms"):
            self.assertGreaterEqual(report[key], 0)
            self.assertLess(report[key], 1000)
        self.assertEqual(report["reconnect_cycles"], 100)
        self.assertEqual(report["fd_delta"], 0)
        self.assertLessEqual(report["rss_delta_kib"], 16 * 1024)
        self.assertEqual(report["soak_payload_bytes"], 10 * 1024 * 1024)
        self.assertEqual(report["soak_frames_per_track"], 640)
        self.assertGreater(report["throughput_kib_s"], 0)
        self.assertLessEqual(report["latency_p50_ms"], report["latency_p95_ms"])
        self.assertLessEqual(report["latency_p95_ms"], report["latency_p99_ms"])
        for key in ("os", "arch", "transport", "chipset", "vid_pid", "status", "throughput_kib_s",
                    "reconnect_cycles", "disconnect_latency_ms", "fd_delta", "rss_delta_kib"):
            self.assertIn(f"| `{key}` |", markdown)
        for name in report["stages"]:
            self.assertIn(f"| {name} | pass |", markdown)

    def test_disconnect_rejects_mismatched_confirmed_bytes(self):
        from pty_bench import PtyBench

        class MiscountedCut(PtyBench):
            def cut(self, channel, timeout):
                result = super().cut(channel, timeout)
                return replace(result, bytes_written=result.bytes_written - 1)

        options = SimpleNamespace(io_timeout=2, disconnect_timeout=1)
        with self.assertRaisesRegex(AssertionError, "bytes_written differs"):
            disconnect(MiscountedCut(), options, {})

    def test_reconnect_rejects_handle_drift(self):
        from pty_bench import PtyBench

        class LeakingBench(PtyBench):
            samples = iter(((10, 1024), (11, 1024)))

            def resources(self):
                return next(self.samples)

        options = SimpleNamespace(io_timeout=2, reconnect_cycles=2,
                                  max_fd_delta=0, max_rss_delta_kib=16384)
        with self.assertRaisesRegex(AssertionError, "handle count grew"):
            reconnect(LeakingBench(), options, {})

    def test_duplicate_frame_is_detected_on_a_pty(self):
        from pty_bench import PtyBench

        with PtyBench().open() as channel:
            original_write = channel.write

            def duplicate(data):
                original_write(data)
                return original_write(data)

            channel.write = duplicate
            with self.assertRaisesRegex(AssertionError, "trailing bytes"):
                transfer(channel, [32], 2)


if __name__ == "__main__":
    unittest.main()
