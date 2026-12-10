"""Prove the public surface gate rejects ArkTS declaration and wire drift."""
import json
from pathlib import Path
import runpy
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
CHECK = runpy.run_path(str(ROOT / "scripts/check-sdk-surface.py"))
MODULE = ROOT / "arkts/src/main/ets"


class ArktsSurfaceGateTests(unittest.TestCase):
    def test_removing_members_and_changing_wire_codes_fails(self):
        originals = Path.read_text
        changes = {
            MODULE / "ALLBlue.ets": ("openNet(", "internalOpenNet("),
            MODULE / "Options.ets": ("preferredMtu?: number", "preferredMtu: number"),
            MODULE / "Wire.ets": ("CustomFlow = 1000", "CustomFlow = 999"),
        }
        schema = json.loads((ROOT / "tests/sdk-contract/surface-schema.json").read_text())

        def mutated(path, *args, **kwargs):
            text = originals(path, *args, **kwargs)
            if path in changes:
                text = text.replace(*changes[path])
            return text

        with patch.object(Path, "read_text", mutated):
            errors = CHECK["audit"](ROOT, schema)
        self.assertIn("arkts ALLBlue.openNet: missing public declaration", errors)
        self.assertIn("arkts BleEndpoint.preferredMtu: missing or changed optionality", errors)
        self.assertIn("arkts WriteMode: wire values differ", errors)


if __name__ == "__main__":
    unittest.main()
