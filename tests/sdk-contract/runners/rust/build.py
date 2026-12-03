"""Build the standalone runner outside the production Cargo workspace."""
import os
import shutil
import subprocess
import sys
from pathlib import Path

directory = Path(sys.argv[1])
project = Path(__file__).resolve().parent
target = Path(os.environ.get("CARGO_TARGET_DIR", directory / "cargo")).resolve()
subprocess.run(["cargo", "build", "--manifest-path", project / "Cargo.toml",
                "--target-dir", target, "--jobs", "2"], check=True)
shutil.copy2(target / "debug/sdk-contract", directory / "rust-contract")
