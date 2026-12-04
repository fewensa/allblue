#!/usr/bin/env python3
"""Run one Linux SDK hotspot test with real sockets and a private NetworkManager fixture."""
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile


def main(command):
    if not command:
        raise SystemExit("Pass the SDK test command and its arguments.")
    fixture = Path(__file__).resolve().parents[1] / "rust/crates/allblue-net/tests/fixtures/nmcli.sh"
    with tempfile.TemporaryDirectory() as directory, socket.socket() as tcp, socket.socket(
        type=socket.SOCK_DGRAM
    ) as udp:
        root = Path(directory)
        shutil.copyfile(fixture, root / "nmcli").chmod(0o700)
        tcp.bind(("127.0.0.1", 0))
        tcp.listen()
        udp.bind(("127.0.0.1", 0))
        tcp.settimeout(3)
        udp.settimeout(3)
        env = dict(os.environ, PATH=directory + os.pathsep + os.environ["PATH"],
                   ALLBLUE_HOTSPOT_TCP_PORT=str(tcp.getsockname()[1]),
                   ALLBLUE_HOTSPOT_UDP_PORT=str(udp.getsockname()[1]))
        subprocess.run(command, env=env, check=True)
        conn, _ = tcp.accept()
        with conn:
            conn.settimeout(3)
            assert conn.recv(1) == b"T", "Expected a byte from the hotspot TCP channel"
        assert udp.recv(2) == b"U", "Expected UDP traffic after closing TCP"
        assert (root / "calls").read_text().splitlines() == ["add", "up", "delete"]
        assert not (root / "current").exists()
        print("TCP and UDP shared one association and released it on last close.")


if __name__ == "__main__":
    main(sys.argv[1:])
