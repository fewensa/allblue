"""Build the .NET 8 transcript runner and use the local SDK libraries."""
import os
import shlex
import subprocess
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
out = Path(sys.argv[1])
subprocess.run(["dotnet", "build", here / "Contract.csproj", "--artifacts-path", out / "managed",
                "--maxcpucount:4", "--output", out / "app"], check=True)
lib = os.environ["ALLBLUE_LIB_DIR"]
search = "DYLD_LIBRARY_PATH" if sys.platform == "darwin" else "LD_LIBRARY_PATH"
script = out / "dotnet"
script.write_text("#!/bin/sh\nexport " + search + "=" + shlex.quote(lib) + ':${' + search + ':-}\n'
                  + "exec dotnet " + shlex.quote(str(out / "app/Contract.dll")) + ' "$@"\n')
script.chmod(0o755)
