"""Desktop hardware adapter backed by the ALLBlue Python SDK and C ABI."""

import asyncio
from contextlib import contextmanager
from dataclasses import replace
import json
import os
import platform
import subprocess
from threading import Lock
from time import perf_counter_ns

from resources import process_resources
from scenarios import Cut, Disconnected, require


class Fixture:
    def __init__(self, command, options):
        self.command = command
        self.request = {
            "transport": options.transport,
            "chipset": options.chipset,
            "device_path": options.device_path,
            "vid_pid": options.vid_pid,
            "endpoint_options": options.endpoint_options,
        }

    def invoke(self, action, timeout, **fields):
        started = perf_counter_ns()
        process = subprocess.run(
            self.command, input=json.dumps(dict(self.request, action=action, **fields)),
            text=True, capture_output=True, timeout=timeout, check=False,
        )
        if process.returncode:
            raise RuntimeError(f"fixture {action} failed ({process.returncode}): {process.stderr.strip()}")
        result = json.loads(process.stdout)
        require(isinstance(result, dict), f"fixture {action} did not return an object")
        if action == "cut":
            timestamp = result["cut_monotonic_ns"]
            count = result["bytes_written"]
            require(type(timestamp) is int and started <= timestamp <= perf_counter_ns(),
                    "fixture cut must use the host perf_counter_ns clock")
            require(type(count) is int, "fixture bytes_written must be an integer")
            return Cut(timestamp, count)
        return result


class SdkWatch:
    def __init__(self, watch, states=False):
        self.watch = watch
        self.states = states
        self.runner = asyncio.Runner()
        self.lock = Lock()

    def get(self, timeout):
        async def receive():
            return await asyncio.wait_for(anext(self.watch), timeout)

        try:
            with self.lock:
                event = self.runner.run(receive())
        except StopAsyncIteration:
            raise RuntimeError("ALLBlue closed the watch") from None
        return event.name.title() if self.states else event

    def close(self):
        # Unsubscribe first to wake an in-progress asynchronous receive.
        self.watch.close()
        with self.lock:
            self.runner.close()


class SdkChannel:
    def __init__(self, channel, bench):
        self.channel = channel
        self.ffi = bench.ffi
        self.library = bench.library
        self.sdk = bench.sdk
        self.check = bench.check

    def write(self, data):
        data = self.ffi.from_buffer("const uint8_t[]", data)
        count = self.ffi.new("size_t *")
        status = self.library.allblue_channel_write_report(
            self.channel._live(), data, len(data), self.sdk.WriteMode.DEFAULT, count,
        )
        try:
            self.check(status)
        except self.sdk.DisconnectedError as error:
            raise Disconnected(count[0]) from error
        return count[0]

    def read_exact(self, length, timeout):
        try:
            return self.channel.read_exact(length, timeout)
        except self.sdk.DisconnectedError as error:
            raise Disconnected() from error

    @contextmanager
    def _watch(self, register, states=False):
        stream = SdkWatch(register(), states)
        try:
            yield stream
        finally:
            stream.close()

    def watch(self):
        return self._watch(self.channel.watch)

    def watch_state(self):
        return self._watch(self.channel.watch_state, states=True)


class SdkBench:
    platform = {"Darwin": "macOS"}.get(platform.system(), platform.system())

    def __init__(self, options):
        import allblue
        from allblue._cdefs import ffi
        from allblue._loader import native
        from allblue.errors import check

        self.sdk = allblue
        self.ffi = ffi
        # The Python convenience method discards the confirmed prefix.
        ffi.cdef("""
            allblue_status_t allblue_channel_write_report(
                allblue_channel_t *, const uint8_t *, size_t, int32_t, size_t *);
        """, override=True)
        self.library = native()
        self.check = check
        self.transport = {
            "serial": allblue.Transport.SERIAL,
            "cdc-acm": allblue.Transport.SERIAL,
            "ble": allblue.Transport.BLE,
            "usb": allblue.Transport.USB,
            "classic": allblue.Transport.CLASSIC,
        }[options.transport]
        self.selector = options.device_path
        self.vid_pid = options.vid_pid
        self.expected_ids = tuple(int(part, 16) for part in self.vid_pid.split(":")) if self.vid_pid else None
        self.device_options = self._endpoint_options(options.endpoint_options)
        self.fixture = Fixture(options.fixture_command, options)
        self.timeout = options.io_timeout
        self.rediscover = False

    def _endpoint_options(self, values):
        enums = {
            "profile": self.sdk.BleProfile,
            "write_with_response": self.sdk.WriteWithResponse,
            "write_mode": self.sdk.WriteMode,
            "backend": self.sdk.UsbBackend,
            "parity": self.sdk.SerialParity,
            "flow_control": self.sdk.SerialFlowControl,
        }
        identities = ("path", "device_id", "vid", "pid")
        require(not any(key in values for key in identities), "select the device with runner arguments")
        return {
            key: enums[key][value] if key in enums and isinstance(value, str) else value
            for key, value in values.items()
        }

    def _match(self, device):
        path = getattr(device.detail, "path", None)
        if self.selector and self.selector not in (device.id, device.name, path):
            if not (path and self.transport == self.sdk.Transport.SERIAL
                    and os.path.realpath(path) == os.path.realpath(self.selector)):
                return False
        return self.expected_ids is None or (
            getattr(device.detail, "vid", None),
            getattr(device.detail, "pid", None),
        ) == self.expected_ids

    def _discover(self):
        devices = self.sdk.ALLBlue.devices(self.transport, self._match)
        require(len(devices) <= 1, "more than one device matched; supply an exact device path or ID")
        if devices and not (self.rediscover and self.transport == self.sdk.Transport.BLE):
            return devices[0]
        self.rediscover = False
        with self.sdk.ALLBlue.discover(self.transport, self._match) as watch:
            with asyncio.Runner() as runner:
                return runner.run(asyncio.wait_for(anext(watch), self.timeout))

    @contextmanager
    def open(self):
        device = self._discover()
        vid = getattr(device.detail, "vid", 0)
        pid = getattr(device.detail, "pid", 0)
        if vid or pid:
            self.vid_pid = f"{vid:04x}:{pid:04x}"
        options = {"ring_capacity": 1024 * 1024, **self.device_options}
        endpoint = replace(device.to_endpoint(), **options)
        with self.sdk.ALLBlue.open(endpoint) as channel:
            yield SdkChannel(channel, self)

    def prepare_fault(self, channel, size):
        self.fixture.invoke("prepare", self.timeout, write_size=size)

    def cut(self, channel, timeout):
        return self.fixture.invoke("cut", timeout)

    def restore(self, timeout):
        self.fixture.invoke("restore", timeout)
        self.rediscover = True

    def resources(self):
        return process_resources()
