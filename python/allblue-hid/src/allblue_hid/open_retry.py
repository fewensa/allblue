from __future__ import annotations

from dataclasses import dataclass
from math import ceil, isfinite
from typing import Any, Callable, TypeVar
import asyncio

from ._cdefs import ffi
from ._loader import native
from .errors import _check


@dataclass(frozen=True)
class OpenRetry:
    """Limit open attempts and their total duration. Delay and timeout are seconds."""

    max_attempts: int
    delay: float
    timeout: float

    def __post_init__(self) -> None:
        if type(self.max_attempts) is not int or not 1 <= self.max_attempts <= 0xFFFFFFFF:
            raise ValueError("max_attempts must be a positive uint32")
        if not isfinite(self.delay) or not 0 <= self.delay <= 0xFFFFFFFF / 1000:
            raise ValueError("delay must be nonnegative and fit in uint32 milliseconds")
        if not isfinite(self.timeout) or not 0 < self.timeout <= 0xFFFFFFFF / 1000:
            raise ValueError("timeout must be positive and fit in uint32 milliseconds")


class _OpenControl:
    def __init__(self, retry: OpenRetry | None) -> None:
        options = ffi.NULL
        if retry is not None:
            options = ffi.new("allblue_hid_open_retry_t *")
            options.struct_size = ffi.sizeof(options[0])
            options.max_attempts = retry.max_attempts
            options.delay_ms = ceil(retry.delay * 1000)
            options.timeout_ms = ceil(retry.timeout * 1000)
        lib = native()
        out = ffi.new("allblue_hid_open_control_t **")
        _check(lib.allblue_hid_open_control_new(options, out))
        self.handle = ffi.gc(out[0], lib.allblue_hid_open_control_free)

    def cancel(self) -> None:
        native().allblue_hid_open_control_cancel(self.handle)

    def open(self, key: str) -> Any:
        if "\0" in key:
            raise ValueError("NUL in HID identifier")
        out = ffi.new("allblue_hid_device_t **")
        _check(native().allblue_hid_open_with_control(key.encode("utf-8"), self.handle, out))
        return out[0]

    def open_fd(self, fd: int, interface_number: int) -> Any:
        out = ffi.new("allblue_hid_device_t **")
        _check(native().allblue_hid_open_android_fd_with_control(fd, interface_number, self.handle, out))
        return out[0]


T = TypeVar("T")


async def _open_async(control: _OpenControl, operation: Callable[[], T], dispose: Callable[[T], None]) -> T:
    task = asyncio.create_task(asyncio.to_thread(operation))
    try:
        return await asyncio.shield(task)
    except asyncio.CancelledError:
        control.cancel()

        def discard(done: asyncio.Task[T]) -> None:
            if not done.cancelled() and done.exception() is None:
                dispose(done.result())

        task.add_done_callback(discard)
        raise
