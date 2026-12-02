"""Transport-independent integrity, fault, reconnect and soak checks."""

from collections import deque
from contextlib import ExitStack
from dataclasses import dataclass
from queue import Empty, Queue
import random
import struct
from threading import Event, Thread
from time import perf_counter, perf_counter_ns
from zlib import crc32


HEADER = struct.Struct("!4sIII")
MAGIC = b"ABH1"
MAX_FRAME = 256 * 1024
FAULT_SIZE = 2 * 1024 * 1024
OCTETS = bytes(range(256))


class Disconnected(ConnectionError):
    def __init__(self, bytes_written=0):
        super().__init__("Disconnected")
        self.bytes_written = bytes_written


class DeadlineExceeded(TimeoutError):
    pass


@dataclass(frozen=True)
class Cut:
    timestamp_ns: int
    bytes_written: int


class Task:
    def __init__(self, work, *args):
        self.started = Event()
        self.done = Event()
        self.value = None
        self.error = None
        self.completed_ns = None

        def run():
            self.started.set()
            try:
                self.value = work(*args)
            except Exception as error:
                self.error = error
            finally:
                self.completed_ns = perf_counter_ns()
                self.done.set()

        Thread(target=run, daemon=True).start()

    def result(self, timeout):
        if not self.done.wait(timeout):
            raise DeadlineExceeded("operation did not wake before its deadline")
        if self.error is not None:
            raise self.error
        return self.value


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def make_frame(sequence, length):
    pattern = OCTETS[:length]
    payload = pattern + random.Random(sequence).randbytes(length - len(pattern))
    return HEADER.pack(MAGIC, sequence, length, crc32(payload)) + payload


def check_frame(read, expected):
    header = read(HEADER.size)
    magic, sequence, length, checksum = HEADER.unpack(header)
    require(magic == MAGIC and 0 < length <= MAX_FRAME, "invalid frame header")
    require(header == expected[:HEADER.size], f"unexpected frame header (sequence {sequence})")
    payload = read(length)
    require(crc32(payload) == checksum, f"CRC-32 mismatch (sequence {sequence})")
    require(payload == expected[HEADER.size:], f"payload mismatch (sequence {sequence})")


class WatchReader:
    def __init__(self, watch, timeout):
        self.watch = watch
        self.timeout = timeout
        self.buffer = bytearray()

    def read(self, length):
        deadline = perf_counter() + self.timeout
        while len(self.buffer) < length:
            remaining = deadline - perf_counter()
            if remaining <= 0:
                raise TimeoutError("watch frame did not arrive before its deadline")
            self.buffer.extend(self.watch.get(remaining))
        result = bytes(self.buffer[:length])
        del self.buffer[:length]
        return result

    def expect_idle(self, quiet):
        require(not self.buffer, "watch returned trailing bytes")
        expect_idle(lambda: self.watch.get(quiet), "watch")


def expect_idle(read, track):
    try:
        extra = read()
    except TimeoutError:
        return
    raise AssertionError(f"{track} returned {len(extra)} unexpected trailing bytes")


def transfer(channel, sizes, timeout, *, window=4, quiet=0.1):
    """Drive the same stream through independent watch and readExact consumers."""
    with channel.watch() as watch:
        watcher = WatchReader(watch, timeout)
        readers = (watcher.read, lambda n: channel.read_exact(n, timeout))
        inboxes = (Queue(), Queue())
        pending = deque()
        stopped = Event()

        def consume(inbox, read, idle):
            while not stopped.is_set():
                try:
                    item = inbox.get(timeout=0.1)
                except Empty:
                    continue
                if item is None:
                    if quiet:
                        idle()
                    return
                frame, started, result = item
                check_frame(read, frame)
                result.put(perf_counter() - started)

        threads = (
            Task(consume, inboxes[0], readers[0], lambda: watcher.expect_idle(quiet)),
            Task(consume, inboxes[1], readers[1], lambda: expect_idle(
                lambda: channel.read_exact(1, quiet), "readExact")),
        )

        def reap(results):
            latencies = []
            deadline = perf_counter() + timeout
            for result, task in zip(results, threads):
                while True:
                    if task.error is not None:
                        task.result(0)
                    remaining = deadline - perf_counter()
                    if remaining <= 0:
                        raise TimeoutError("echo did not arrive on both tracks")
                    try:
                        latencies.append(result.get(timeout=min(remaining, 0.02)))
                        break
                    except Empty:
                        continue
            return max(latencies)

        latencies = []
        start = perf_counter()
        try:
            for sequence, size in enumerate(sizes):
                if len(pending) == window:
                    latencies.append(reap(pending.popleft()))
                frame = make_frame(sequence, size)
                sent = perf_counter()
                results = (Queue(1), Queue(1))
                pending.append(results)
                for inbox, result in zip(inboxes, results):
                    inbox.put((frame, sent, result))
                require(channel.write(frame) == len(frame), f"short write (sequence {sequence})")
            while pending:
                latencies.append(reap(pending.popleft()))
            duration = perf_counter() - start
            for inbox in inboxes:
                inbox.put(None)
            for task in threads:
                task.result(timeout)
        finally:
            stopped.set()
            # Close subscriptions after readers have exited whenever the adapter responds.
            for task in threads:
                task.done.wait(timeout)
    return duration, latencies


def integrity(bench, options, report):
    rng = random.Random(136)
    sizes = [1, 2, 255, 256, 257, 4095, 4096, MAX_FRAME - 1, MAX_FRAME]
    sizes += [rng.randint(1, MAX_FRAME) for _ in range(3)]
    with bench.open() as channel:
        transfer(channel, sizes, options.io_timeout, window=1)
    report["integrity_frames"] = len(sizes)
    report["integrity_payload_bytes"] = sum(sizes)


def disconnect(bench, options, report):
    timeout = options.disconnect_timeout
    payload = OCTETS * (FAULT_SIZE // len(OCTETS))
    try:
        with bench.open() as channel, channel.watch_state() as states:
            bench.prepare_fault(channel, len(payload))

            def state_event():
                deadline = perf_counter() + options.io_timeout
                while states.get(max(0, deadline - perf_counter())) != "Disconnected":
                    if perf_counter() >= deadline:
                        raise TimeoutError("watchState never delivered Disconnected")
                return perf_counter_ns()

            state = Task(state_event)

            def read_until_disconnect():
                try:
                    channel.read_exact(len(payload) + 1, options.io_timeout)
                except Disconnected:
                    return
                raise AssertionError("readExact completed without a disconnect")

            def write_until_disconnect():
                try:
                    channel.write(payload)
                except Disconnected as error:
                    return error.bytes_written
                raise AssertionError("write completed without a disconnect")

            reader = Task(read_until_disconnect)
            require(reader.started.wait(timeout), "readExact did not start")
            writer = Task(write_until_disconnect)
            require(writer.started.wait(timeout), "write did not start")
            cut = bench.cut(channel, options.io_timeout)
            with ExitStack() as waits:
                # Check all three wakeups even if the first one fails.
                def remaining():
                    return max(0, timeout - elapsed(cut.timestamp_ns))

                for task in (state, reader, writer):
                    waits.callback(lambda task=task: task.done.wait(remaining()))
                event_ns = state.result(remaining())
                latency = (event_ns - cut.timestamp_ns) / 1e6
                report["disconnect_latency_ms"] = round(latency, 3)
                for name, task in (("read", reader), ("write", writer)):
                    task.result(remaining())
                    wake_ms = (task.completed_ns - cut.timestamp_ns) / 1e6
                    report[f"disconnect_{name}_latency_ms"] = round(wake_ms, 3)
                    require(0 <= wake_ms <= timeout * 1000, f"{name} did not wake promptly after cut")
                require(0 <= latency <= timeout * 1000, "Disconnected event fell outside the deadline")
                report["bytes_written"] = writer.value
                report["fixture_bytes_written"] = cut.bytes_written
                require(0 < cut.bytes_written < len(payload), "fixture did not cut during the write")
                require(writer.value == cut.bytes_written, "bytes_written differs from fixture count")
    finally:
        bench.restore(options.io_timeout)


def elapsed(timestamp_ns):
    return (perf_counter_ns() - timestamp_ns) / 1e9


def reconnect(bench, options, report):
    # Warm up one complete cycle before sampling lazy runtime allocations.
    with bench.open() as channel:
        transfer(channel, [32], options.io_timeout, quiet=0)
    before = bench.resources()
    report["reconnect_cycles"] = 0
    for _ in range(options.reconnect_cycles):
        with bench.open() as channel:
            transfer(channel, [32], options.io_timeout, quiet=0)
        report["reconnect_cycles"] += 1
    after = bench.resources()
    report["fd_delta"] = after[0] - before[0]
    report["rss_delta_kib"] = after[1] - before[1]
    require(report["fd_delta"] <= options.max_fd_delta, "handle count grew beyond its budget")
    require(report["rss_delta_kib"] <= options.max_rss_delta_kib, "RSS grew beyond its budget")


def soak(bench, options, report):
    frame_size = 16 * 1024
    whole, rest = divmod(options.soak_bytes, frame_size)
    sizes = [frame_size] * whole + ([rest] if rest else [])
    with bench.open() as channel:
        duration, latencies = transfer(channel, sizes, options.io_timeout)
    report["throughput_kib_s"] = round(options.soak_bytes / (1024 * duration), 3)
    report["soak_payload_bytes"] = options.soak_bytes
    report["soak_frames_per_track"] = len(sizes)
    report["dropped_frames"] = report["duplicated_frames"] = 0
    ordered = sorted(latencies)
    for percentile in (50, 95, 99):
        rank = (percentile * len(ordered) + 99) // 100
        report[f"latency_p{percentile}_ms"] = round(ordered[rank - 1] * 1000, 3)


STAGES = (integrity, disconnect, reconnect, soak)
