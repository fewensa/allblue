#!/usr/bin/env python3
"""Exercise the failure paths without modifying the checkout."""
import json
import runpy
import shutil
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
CONTRACT = ROOT / "tests/sdk-contract"
compiler = runpy.run_path(str(HERE / "compile-contract-vectors.py"))
runner = runpy.run_path(str(HERE / "run-sdk-contract.py"))
surface = runpy.run_path(str(HERE / "check-sdk-surface.py"))


class GateTests(unittest.TestCase):
    def test_receipt_rejection(self):
        expected = {"first": 2, "second": 1}
        good = "CONTRACT_PASS c11 first 2\nCONTRACT_PASS c11 second 1"
        verify = runner["verify"]
        verify("c11", expected, good)
        for bad in (good.splitlines()[0], good + "\n" + good, good.replace(" 2", " 1"),
                    good.replace("c11", "rust-sync"), good + "\nCONTRACT_PASS c11 third 1",
                    good.replace("first 2", "first 2 extra"), good.replace("first 2", "first 0"),
                    *(good + "\nCONTRACT_" + status + " c11 first" for status in ("SKIP", "FAIL", "EXCEPTION"))):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                verify("c11", expected, bad)

    def test_manifest_and_determinism(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            compile_vectors = compiler["compile_vectors"]
            manifest = compile_vectors(CONTRACT / "vectors", out)
            self.assertGreaterEqual(len(manifest), 55)
            original = [(out / name).read_bytes() for name in ("manifest.json", "contract.vec")]
            compile_vectors(CONTRACT / "vectors", out)
            self.assertEqual(original, [(out / name).read_bytes() for name in ("manifest.json", "contract.vec")])
            caps = json.loads((CONTRACT / "surface-schema.json").read_text())["capabilities"]
            for mode, flags in caps.items():
                expected = runner["required"](manifest, flags)
                self.assertEqual("cancel_pending_read" in expected, flags["operation_cancel"], mode)
                self.assertEqual("credit_stall_partial" in expected, flags["write_stall_timeout"], mode)
                self.assertEqual("hid_short_buffer_retries" in expected, flags["hid"], mode)
                self.assertIn("driver_timeout_partial", expected)
                self.assertEqual(expected["error_cancelled"], 2)
                self.assertEqual(expected["net_transport_wire_code"], 1)

    def test_network_receipts_by_runtime(self):
        caps = json.loads((CONTRACT / "surface-schema.json").read_text())["capabilities"]
        native = {
            "tcp_bound_binary_echo": 2, "tcp_delayed_reader_lossless": 129,
            "tcp_fin_terminal": 2, "tcp_reset_terminal": 2,
            "udp_packet_boundaries_and_sender": 6, "udp_shared_local_port_responses": 2,
            "mdns_office_unit": 1, "wifi_scan_and_current": 4,
            "wifi_inflight_cancel": 1, "wifi_unsupported_security": 1,
        }
        with tempfile.TemporaryDirectory() as tmp:
            manifest = compiler["compile_vectors"](CONTRACT / "vectors", Path(tmp))
            for mode, flags in caps.items():
                with self.subTest(mode=mode):
                    expected = runner["required"](manifest, flags)
                    selected = {name: expected[name] for name in native if name in expected}
                    self.assertEqual(selected, {} if mode in runner["WEB_MODES"] else native)
                    self.assertEqual("wifi_web_scan_unsupported" in expected, mode == "dart-web")
                    self.assertEqual("wifi_miniapp_scan_current_cancel" in expected, mode == "ts-miniapp")
            caps = dict(caps["c11"], extended_security=False)
            expected = runner["required"](manifest, caps)
            self.assertNotIn("wifi_unsupported_security", expected)
            self.assertEqual(expected["wifi_inflight_cancel"], 1)

    def test_invalid_network_cases(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            vectors = root / "vectors"
            shutil.copytree(CONTRACT / "vectors", vectors)
            path = vectors / "06_net_transport.json"
            original = path.read_text()
            for name, changes, step in (
                ("tcp_fin_terminal", {"requires_capability": "hid"}, None),
                ("tcp_delayed_reader_lossless", {"length": 262143}, -1),
                ("udp_packet_boundaries_and_sender", {"length": 1473}, -1),
                ("mdns_office_unit", {"op": "open_probe"}, 0),
                ("wifi_inflight_cancel", {"requires_capability": "web_scan"}, None),
            ):
                with self.subTest(case=name):
                    suite = json.loads(original)
                    case = next(c for c in suite["cases"] if c["id"] == name)
                    (case if step is None else case["steps"][step]).update(changes)
                    path.write_text(json.dumps(suite))
                    with self.assertRaises(ValueError):
                        compiler["compile_vectors"](vectors, root / "out")

    def test_invalid_operation_argument_and_duplicate_id(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            vectors = root / "vectors"
            shutil.copytree(CONTRACT / "vectors", vectors)
            path = next(vectors.glob("01_*.json"))
            original = path.read_text()
            for mutate in (
                lambda case: case["steps"][0].update(op="unknown"),
                lambda case: case["steps"][0].update(ring_capacity=True),
                lambda case: case["steps"][0].update(typo=42),
                lambda case: case.update(id="error_busy"),
            ):
                suite = json.loads(original)
                mutate(suite["cases"][0])
                path.write_text(json.dumps(suite))
                with self.assertRaises(ValueError):
                    compiler["compile_vectors"](vectors, root / "out")

    def test_member_and_discriminant_drift(self):
        # Keep all other declarations real and change only the inputs being tested.
        from unittest.mock import patch
        read = Path.read_text
        def mutated(path, *args, **kwargs):
            text = read(path, *args, **kwargs)
            if path == ROOT / "ts/packages/core/src/errors.ts":
                return text.replace("CANCELLED: -11", "CANCELLED: -12")
            if path == ROOT / "zig/src/types.zig":
                return text.replace("custom_flow = 1000", "custom_flow = 999")
            if path == ROOT / "swift/Sources/ALLBlue/NetEndpoints.swift":
                return text.replace("public struct UdpEndpoint", "private struct UdpEndpoint")
            if path == ROOT / "ts/packages/core/src/device.ts":
                return text.replace("net: 5", "net: 6")
            if path == ROOT / "ts/packages/node/src/entry.ts":
                return text.replace("\n  open,\n", "\n  internalOpen: open,\n")
            if path == ROOT / "go/ble/endpoint.go":
                return text.replace("= model.ProfileIvtFF00", "= model.ProfileAuto")
            if path == ROOT / "dotnet/src/ALLBlue/ALLBlueChannel.cs":
                return text.replace("public ConnectionState State\n", "public ConnectionState LastState\n")
            if path == ROOT / "ts/packages/miniapp/src/channel.ts":
                return text.replace("async clearReadBuffer(", "async clearOtherBuffer(")
            return text

        schema = json.loads((CONTRACT / "surface-schema.json").read_text())
        with patch.object(Path, "read_text", mutated):
            errors = surface["audit"](ROOT, schema)
        self.assertEqual(len(errors), 8, errors)
        self.assertTrue(any("ts-node root.open: missing public declaration" in e for e in errors))
        self.assertTrue(any("BleProfile.IvtFf00 expected 1, got 0" in e for e in errors))
        self.assertTrue(any("dotnet channel.state: missing public declaration" in e for e in errors))
        self.assertTrue(any("Status.Cancelled expected -11, got -12" in e for e in errors))
        self.assertTrue(any("swift net.UdpEndpoint" in e for e in errors))
        self.assertTrue(any("Transport.Net expected 5, got 6" in e for e in errors))
        self.assertTrue(any("WriteMode.CustomFlow expected 1000, got 999" in e for e in errors))
        self.assertTrue(any("ts-miniapp channel.clearReadBuffer" in e for e in errors))


if __name__ == "__main__":
    unittest.main()
