from __future__ import annotations

import asyncio
from collections import deque
from threading import Condition
from typing import Any, Awaitable, Callable, Generic, TypeVar
from weakref import finalize

from dataclasses import dataclass
import math
import os
from threading import RLock
from weakref import WeakSet

from ._cdefs import ffi
from ._loader import native
from .open_retry import OpenRetry, _OpenControl, _open_async
from .output_write import HidWriteReport, _PreparedOutput
from .errors import ALLBlueCancelledError as ALLBlueCancelledError, _check
from .discovery_state import is_discovering, watch_discovery_state

T = TypeVar("T")
W = TypeVar("W", bound="_Subscription[Any]")


class _Inbox(Generic[T]):
    def __init__(self) -> None:
        self.condition = Condition()
        self.items: deque[T] = deque(maxlen=256)
        self.closed = False
        self.error: BaseException | None = None
        self.waiters: set[tuple[asyncio.AbstractEventLoop, asyncio.Event]] = set()

    def _wake(self) -> None:
        self.condition.notify_all()
        for loop, event in self.waiters:
            if not loop.is_closed():
                loop.call_soon_threadsafe(event.set)
        self.waiters.clear()

    def push(self, value: T) -> None:
        with self.condition:
            if not self.closed:
                self.items.append(value)
                self._wake()

    def fail(self, error: BaseException) -> None:
        with self.condition:
            if self.error is None and not self.closed:
                self.error = error.with_traceback(None)
                self._wake()

    def raise_if_failed(self) -> None:
        # Called under the condition after earlier device notifications have drained.
        if self.error is not None and not self.items:
            error, self.error = self.error, None
            self.closed = True
            raise error

    def finish(self) -> None:
        with self.condition:
            self.closed = True
            self.items.clear()
            self._wake()


class _Subscription(Generic[T]):
    def __init__(self, inbox: _Inbox[T], stop: Callable[[], None], pins: tuple[Any, ...],
                 predicate: Callable[[T], bool] | None = None) -> None:
        self._inbox = inbox
        self._predicate = predicate
        self._release = finalize(self, self._stop, inbox, stop, pins)

    @staticmethod
    def _stop(inbox: _Inbox[T], stop: Callable[[], None], pins: tuple[Any, ...]) -> None:
        # The finalizer retains pins through the native callback drain.
        try:
            stop()
        finally:
            inbox.finish()

    def close(self) -> None:
        self._release()

    def __enter__(self: W) -> W:
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()

    async def __aenter__(self: W) -> W:
        return self

    async def __aexit__(self, *exc: object) -> None:
        await asyncio.to_thread(self.close)

    def __iter__(self: W) -> W:
        return self

    def __next__(self) -> T:
        box = self._inbox
        while True:
            with box.condition:
                box.condition.wait_for(lambda: box.closed or bool(box.items) or box.error is not None)
                box.raise_if_failed()
                if box.closed:
                    raise StopIteration
                value = box.items.popleft()
            if self._predicate is None or self._predicate(value):
                return value

    def __aiter__(self: W) -> W:
        return self

    async def __anext__(self) -> T:
        box = self._inbox
        loop = asyncio.get_running_loop()
        while True:
            with box.condition:
                box.raise_if_failed()
                if box.closed:
                    raise StopAsyncIteration
                if box.items:
                    value = box.items.popleft()
                    event = None
                else:
                    event = asyncio.Event()
                    box.waiters.add((loop, event))
            if event is not None:
                try:
                    await event.wait()
                finally:
                    with box.condition:
                        box.waiters.discard((loop, event))
            elif self._predicate is None or self._predicate(value):
                return value



@dataclass(frozen=True)
class ALLBlueHidInfo:
    id: str
    path: str
    vid: int = 0
    pid: int = 0
    release_number: int = 0
    usage_page: int = 0
    usage: int = 0
    bus_type: int = 0
    serial_number: str | None = None
    manufacturer: str | None = None
    product: str | None = None
    max_input_report_len: int = 0
    max_output_report_len: int = 0
    max_feature_report_len: int = 0


class HidDeviceWatcher(_Subscription[ALLBlueHidInfo]):
    """Receive HID discovery events."""


class HidReportWatcher(_Subscription[tuple[int, bytes]]):
    """Receive report ID and payload pairs."""


def _text(p: Any) -> str:
    return bytes(ffi.string(p)).decode("utf-8") if p else ""


def _info(p: Any) -> ALLBlueHidInfo:
    return ALLBlueHidInfo(_text(p.id), _text(p.path), p.vid, p.pid, p.release_number,
                          p.usage_page, p.usage, p.bus_type, _text(p.serial_number) or None,
                          _text(p.manufacturer) or None, _text(p.product) or None,
                          p.max_input_report_len, p.max_output_report_len, p.max_feature_report_len)


def _received(report_id: int, data: Any, length: int, ctx: Any) -> None:
    ffi.from_handle(ctx).push((report_id, bytes(ffi.buffer(data, length))))


class ALLBlueHidDevice:
    is_discovering = staticmethod(is_discovering)
    watch_discovery_state = staticmethod(watch_discovery_state)

    def __init__(self, pointer: Any) -> None:
        self._lib = native()
        self._ptr = ffi.gc(pointer, self._lib.allblue_hid_free)
        self._lock = RLock()
        self._watchers: WeakSet[HidReportWatcher] = WeakSet()

    @staticmethod
    def devices(filter: Callable[[ALLBlueHidInfo], bool] | None = None) -> list[ALLBlueHidInfo]:
        lib = native()
        out = ffi.new("allblue_hid_info_t **")
        count = ffi.new("size_t *")
        _check(lib.allblue_hid_devices(ffi.NULL, ffi.NULL, out, count))
        try:
            items = [_info(out[0][i]) for i in range(count[0])]
        finally:
            lib.allblue_hid_devices_free(out[0], count[0])
        return items if filter is None else [item for item in items if filter(item)]

    @staticmethod
    def discover(filter: Callable[[ALLBlueHidInfo], bool] | None = None) -> HidDeviceWatcher:
        lib = native()
        box: _Inbox[ALLBlueHidInfo] = _Inbox()
        out = ffi.new("allblue_hid_discover_watcher_t **")
        lock = RLock()

        @ffi.callback("allblue_hid_doorbell_fn")
        def ready(_: Any) -> None:
            with lock:
                if not out[0]:
                    return
                item = ffi.new("allblue_hid_info_t **")
                try:
                    while True:
                        _check(lib.allblue_hid_discover_watcher_try_next(out[0], item))
                        if not item[0]:
                            return
                        try:
                            box.push(_info(item[0]))
                        finally:
                            lib.allblue_hid_devices_free(item[0], 1)
                except (Exception, asyncio.CancelledError) as error:
                    box.fail(error)

        def stop() -> None:
            with lock:
                handle, out[0] = out[0], ffi.NULL
            lib.allblue_hid_discover_watcher_close(handle)

        _check(lib.allblue_hid_discover_watcher_open(0, ready, ffi.NULL, out))
        return HidDeviceWatcher(box, stop, (ready,), filter)

    @staticmethod
    def open(info: ALLBlueHidInfo, *, retry: OpenRetry | None = None) -> ALLBlueHidDevice:
        identifier = info.id or info.path
        if retry is not None:
            return ALLBlueHidDevice(_OpenControl(retry).open(identifier))
        if "\0" in identifier:
            raise ValueError("NUL in HID identifier")
        out = ffi.new("allblue_hid_device_t **")
        _check(native().allblue_hid_open(identifier.encode("utf-8"), out))
        return ALLBlueHidDevice(out[0])

    @staticmethod
    async def open_async(info: ALLBlueHidInfo, *, retry: OpenRetry | None = None) -> ALLBlueHidDevice:
        control = _OpenControl(retry)
        return await _open_async(control, lambda: ALLBlueHidDevice(control.open(info.id or info.path)),
                                 ALLBlueHidDevice.close)

    @staticmethod
    def open_android_fd(fd: int, interface_number: int, *, retry: OpenRetry | None = None) -> ALLBlueHidDevice:
        return ALLBlueHidDevice(_OpenControl(retry).open_fd(fd, interface_number))

    @staticmethod
    async def open_android_fd_async(fd: int, interface_number: int, *,
                                    retry: OpenRetry | None = None) -> ALLBlueHidDevice:
        control = _OpenControl(retry)
        # Keep a private descriptor valid even when task cancellation races worker admission.
        owned = os.dup(fd)
        release = finalize(control, os.close, owned)

        def open_device() -> ALLBlueHidDevice:
            try:
                return ALLBlueHidDevice(control.open_fd(owned, interface_number))
            finally:
                release()

        return await _open_async(control, open_device, ALLBlueHidDevice.close)

    def _live(self) -> Any:
        ptr = self._ptr
        if ptr is None:
            raise ConnectionError("HID device closed")
        return ptr

    def write_output_report(self, report_id: int, payload: bytes | bytearray | memoryview) -> int:
        data = ffi.from_buffer("const uint8_t[]", payload)
        count = ffi.new("size_t *")
        _check(self._lib.allblue_hid_write_output_report(self._live(), report_id, data, len(data), count))
        return int(count[0])

    def _prepare_output(self) -> _PreparedOutput:
        with self._lock:
            return _PreparedOutput(self._lib, self._live())

    def write_report(
        self, report_id: int, payload: bytes | bytearray | memoryview,
        on_submitted: Callable[[], None] | None = None,
    ) -> HidWriteReport:
        """Send one output report and preserve progress. Byte counts exclude its ID."""
        return self._prepare_output().write(report_id, payload, on_submitted)

    def write_report_async(
        self, report_id: int, payload: bytes | bytearray | memoryview,
        on_submitted: Callable[[], None] | None = None,
    ) -> Awaitable[HidWriteReport]:
        """Admit this output report now and execute it on an asyncio worker."""
        return asyncio.to_thread(self._prepare_output().write, report_id, bytes(payload), on_submitted)

    def cancel_writes(self) -> None:
        with self._lock:
            try:
                cancel = self._lib.allblue_hid_cancel_writes
            except AttributeError as exc:
                raise NotImplementedError("Native HID write cancellation is unavailable") from exc
            _check(cancel(self._live()))

    def clear_read_buffer(self) -> None:
        _check(self._lib.allblue_hid_clear_read_buffer(self._live()))

    def read_input_report(self, max_length: int = 64, timeout: float | None = 2.0) -> tuple[int, bytes]:
        if timeout is not None and timeout < 0:
            raise ValueError("Negative timeout")
        ms = -1 if timeout is None else math.ceil(timeout * 1000)
        data = ffi.new("uint8_t[]", max_length)
        report_id = ffi.new("uint8_t *")
        count = ffi.new("size_t *")
        _check(self._lib.allblue_hid_read_input_report(self._live(), report_id, data, max_length, ms, count))
        return report_id[0], bytes(ffi.buffer(data, count[0]))

    def send_feature_report(self, report_id: int, payload: bytes | bytearray | memoryview) -> None:
        data = ffi.from_buffer("const uint8_t[]", payload)
        _check(self._lib.allblue_hid_send_feature_report(self._live(), report_id, data, len(data)))

    def get_feature_report(self, report_id: int, max_length: int = 64) -> bytes:
        dest = ffi.new("uint8_t[]", max_length)
        count = ffi.new("size_t *")
        _check(self._lib.allblue_hid_get_feature_report(self._live(), report_id, dest, max_length, count))
        return bytes(ffi.buffer(dest, count[0]))

    def watch_input_reports(self) -> HidReportWatcher:
        box: _Inbox[tuple[int, bytes]] = _Inbox()
        cb = ffi.callback("allblue_hid_watch_report_fn", _received)
        ctx = ffi.new_handle(box)
        watch_id = ffi.new("uint64_t *")
        with self._lock:
            ptr = self._live()
            lib = self._lib
            lock = self._lock
            _check(lib.allblue_hid_watch_input_reports(ptr, cb, ctx, watch_id))

            def stop() -> None:
                with lock:
                    status = lib.allblue_hid_unwatch(ptr, watch_id[0])
                    # Disconnect may already have drained this subscription.
                    if status != -2:
                        _check(status)

            watcher = HidReportWatcher(box, stop, (cb, ctx))
            self._watchers.add(watcher)
            return watcher

    def close(self) -> None:
        with self._lock:
            if self._ptr is not None:
                for watcher in list(self._watchers):
                    watcher.close()
                _check(self._lib.allblue_hid_close(self._ptr))
                self._ptr = None

    def __enter__(self) -> ALLBlueHidDevice:
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()
