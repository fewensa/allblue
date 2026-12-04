"""Exercise two exact USB endpoints with distinguishable responses to one probe."""
import argparse
from dataclasses import replace
import json
import platform
import sys
import time

import allblue


def record(event, **details):
    print(json.dumps({"event": event, **details}), flush=True)


def snapshot():
    return {row.id: row for row in allblue.devices(allblue.Transport.USB)}


def exchange(endpoint, probe, expected):
    with allblue.open(endpoint) as channel:
        channel.write(probe)
        actual = channel.read_exact(len(expected), timeout=5.0)
        if actual != expected:
            raise RuntimeError(f"{endpoint.device_id}: expected {expected.hex()}, received {actual.hex()}")
    record("exchange", id=endpoint.device_id, receipt=actual.hex())


def run(options):
    rows = snapshot()
    if options.id_a == options.id_b or options.id_a not in rows or options.id_b not in rows:
        raise ValueError("Select two distinct, currently discovered USB IDs")
    a, b = (rows[id_].to_endpoint() for id_ in (options.id_a, options.id_b))
    if (a.device_id, b.device_id) != (options.id_a, options.id_b):
        raise RuntimeError("Discovery lost the selected endpoint ID")
    if (a.vid, a.pid, a.serial_number) != (b.vid, b.pid, b.serial_number):
        raise ValueError("Use identical VID/PID and absent or duplicate serials")
    if not options.probe or not options.reply_a or not options.reply_b or options.reply_a == options.reply_b:
        raise ValueError("Use one nonempty probe and distinct nonempty replies")
    backend = allblue.UsbBackend[options.backend]
    a, b = replace(a, backend=backend), replace(b, backend=backend)
    record("selected", host=platform.platform(), requested_backend=backend.name,
           vid=a.vid, pid=a.pid, serial_present=a.serial_number is not None,
           a=a.device_id, b=b.device_id, interface_a=a.interface_number, interface_b=b.interface_number)
    exchange(a, options.probe, options.reply_a)

    print("Unplug A now. Leave B attached.", file=sys.stderr, flush=True)
    deadline = time.monotonic() + options.detach_timeout
    while True:
        attached = snapshot()
        if b.device_id not in attached:
            raise RuntimeError("Peer B disappeared while waiting for A to detach")
        if a.device_id not in attached:
            break
        if time.monotonic() >= deadline:
            raise TimeoutError("A is still present")
        time.sleep(0.25)

    try:
        with allblue.open(a):
            raise RuntimeError("Retained endpoint A opened after detach")
    except allblue.NotFoundError:
        record("stale_not_found", id=a.device_id)
    exchange(b, options.probe, options.reply_b)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--id-a", required=True)
    parser.add_argument("--id-b", required=True)
    parser.add_argument("--probe", required=True, type=bytes.fromhex, help="approved command in hex")
    parser.add_argument("--reply-a", required=True, type=bytes.fromhex)
    parser.add_argument("--reply-b", required=True, type=bytes.fromhex)
    parser.add_argument("--backend", choices=[b.name for b in allblue.UsbBackend], default="AUTO")
    parser.add_argument("--detach-timeout", type=int, default=60, help="seconds to unplug A")
    run(parser.parse_args())
