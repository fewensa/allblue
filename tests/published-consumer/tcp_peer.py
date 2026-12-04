"""Run a consumer against a one-byte TCP request/reply fixture on loopback."""
import argparse
from concurrent.futures import Future
import os
import socket
import subprocess
from threading import Thread


def serve(listener, connections, result):
    try:
        for _ in range(connections):
            client, _ = listener.accept()
            with client:
                client.settimeout(10)
                if client.recv(1) != b"A":
                    raise ValueError("Peer did not receive request byte 0x41")
                client.sendall(b"B")
                if client.recv(1):
                    raise ValueError("Unexpected trailing bytes from consumer")
    except Exception as exc:
        result.set_exception(exc)
    else:
        result.set_result(None)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--connections", type=int, default=1)
    parser.add_argument("command", nargs="+")
    args = parser.parse_args()
    if args.connections < 1:
        parser.error("--connections must be positive")
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        result = Future()
        Thread(target=serve, args=(listener, args.connections, result), daemon=True).start()
        port = str(listener.getsockname()[1])
        subprocess.run(args.command, check=True, timeout=120, env=dict(os.environ, TCP_PORT=port))
        result.result(timeout=10)


if __name__ == "__main__":
    main()
