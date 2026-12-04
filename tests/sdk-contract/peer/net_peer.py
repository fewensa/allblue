"""Loopback wire peers for the native SDK transcript modes."""
from concurrent.futures import Future
from contextlib import contextmanager, ExitStack
import socket
import struct
import threading

HOST = "127.0.0.1"


def burst(length):
    return bytes((i ^ (i >> 8) ^ (i >> 16)) & 255 for i in range(length))


def tcp_peer(listener, scenario, steps):
    client, (ip, _) = listener.accept()
    with client:
        client.settimeout(8)
        if ip != HOST:
            raise ValueError(f"TCP source {ip} differs from requested binding {HOST}")
        expected = bytes.fromhex(next(s.split()[1] for s in steps if s.startswith("ASSERT_WRITE ")))
        with client.makefile("rb") as stream:
            if stream.read(len(expected)) != expected:
                raise ValueError("Unexpected TCP request")
        if scenario == "echo":
            client.sendall(expected)
        elif scenario == "burst":
            size = sum(int(s.split()[1]) for s in steps if s.startswith("ASSERT_READ_EXACT "))
            client.sendall(burst(size))
        elif scenario == "fin":
            client.shutdown(socket.SHUT_WR)
        elif scenario == "reset":
            client.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
            return
        else:
            raise ValueError(f"Unknown TCP scenario {scenario}")
        if client.recv(1):
            raise ValueError("Unexpected trailing TCP data")


def dns_name(name):
    return b"".join(bytes([len(part)]) + part.encode("ascii") for part in name.split(".")) + b"\0"


def dns_record(owner, kind, body):
    return owner + struct.pack("!HHIH", kind, 1, 60, len(body)) + body


def udp_peer(sock, action, steps, local_port):
    if action == "OPEN_UDP":
        for step in steps:
            if not step.startswith("ASSERT_WRITE "):
                continue
            data, addr = sock.recvfrom(65535)
            if data != bytes.fromhex(step.split()[1]) or addr[0] != HOST:
                raise ValueError("Unexpected UDP datagram or source address")
            sock.sendto(data, addr)
    elif action == "OPEN_PROBE":
        queries = set()
        for _ in range(2):
            data, addr = sock.recvfrom(128)
            if addr != (HOST, local_port):
                raise ValueError(f"Probes must originate from the shared port {local_port}, got {addr}")
            queries.add(data)
        if queries != {b"\x07", b"\x08"}:
            raise ValueError(f"Missing distinct probe requests: {queries}")
        for reply in [b"\0", b"\x01\x02\x03\x04"]:
            sock.sendto(reply, addr)
    else:
        query, addr = sock.recvfrom(2048)
        service = dns_name("_pdl-datastream._tcp.local")
        if query[12:] != service + struct.pack("!HH", 12, 1) or addr[0] != HOST:
            raise ValueError(f"Unexpected DNS-SD question {query.hex()}")
        owner = dns_name("Office Unit._pdl-datastream._tcp.local")
        host = dns_name("office.local")
        records = [dns_record(service, 12, owner),
                   dns_record(owner, 33, struct.pack("!HHH", 0, 0, sock.getsockname()[1]) + host),
                   dns_record(host, 1, socket.inet_aton(HOST)),
                   dns_record(owner, 16, b"\x06id=176\x08mode=raw")]
        sock.sendto(query[:2] + struct.pack("!5H", 0x8400, 0, 4, 0, 0) + b"".join(records), addr)


def serve(function, *args):
    done = Future()
    def worker():
        try:
            function(*args)
        except Exception as exc:
            done.set_exception(exc)
        else:
            done.set_result(None)
    threading.Thread(target=worker, daemon=True).start()
    return done


@contextmanager
def prepare(blocks):
    """Allocate live endpoints and join peer assertions before accepting receipts."""
    futures = []
    with ExitStack() as stack:
        output = []
        for block in blocks:
            lines = block.splitlines()
            op, *args = lines[1].split()
            tcp = op in ("OPEN_TCP", "OPEN_ACCESS_TCP")
            if tcp or op in ("OPEN_UDP", "OPEN_PROBE", "OPEN_MDNS"):
                kind = socket.SOCK_STREAM if tcp else socket.SOCK_DGRAM
                sock = stack.enter_context(socket.socket(socket.AF_INET, kind))
                sock.bind((HOST, 0))
                sock.settimeout(90)
                local_port = None
                if tcp:
                    sock.listen(1)
                    future = serve(tcp_peer, sock, args[0], lines[2:])
                else:
                    if op == "OPEN_PROBE":
                        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as reserved:
                            reserved.bind((HOST, 0))
                            local_port = reserved.getsockname()[1]
                    future = serve(udp_peer, sock, op, lines[2:], local_port)
                futures.append(future)
                lines[1] = f"{op} {sock.getsockname()[1]}"
                if local_port:
                    lines[1] += f" {local_port}"
            output.extend([*lines, "END_CASE"])
        yield "\n".join(output) + "\n"
        for future in futures:
            future.result(timeout=8)
