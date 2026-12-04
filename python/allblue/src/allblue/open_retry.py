from __future__ import annotations

from dataclasses import dataclass
from math import ceil, isfinite
from typing import Any

from ._cdefs import ffi
from ._loader import native
from .errors import InvalidArgError, check


@dataclass(frozen=True)
class OpenRetry:
    """Limit open attempts and their total duration. Delay and timeout are seconds."""

    max_attempts: int
    delay: float
    timeout: float

    def __post_init__(self) -> None:
        if type(self.max_attempts) is not int or not 1 <= self.max_attempts <= 0xFFFFFFFF:
            raise InvalidArgError("max_attempts must be a positive uint32")
        if not isfinite(self.delay) or not 0 <= self.delay <= 0xFFFFFFFF / 1000:
            raise InvalidArgError("delay must be nonnegative and fit in uint32 milliseconds")
        if not isfinite(self.timeout) or not 0 < self.timeout <= 0xFFFFFFFF / 1000:
            raise InvalidArgError("timeout must be positive and fit in uint32 milliseconds")


class _OpenControl:
    def __init__(self, retry: OpenRetry | None) -> None:
        options = ffi.NULL
        if retry is not None:
            options = ffi.new("allblue_open_retry_t *")
            options.struct_size = ffi.sizeof(options[0])
            options.max_attempts = retry.max_attempts
            options.delay_ms = ceil(retry.delay * 1000)
            options.timeout_ms = ceil(retry.timeout * 1000)
        lib = native()
        out = ffi.new("allblue_open_control_t **")
        check(lib.allblue_open_control_new(options, out))
        self.handle = ffi.gc(out[0], lib.allblue_open_control_free)

    def cancel(self) -> None:
        native().allblue_open_control_cancel(self.handle)

    def open(self, kind: int, typed: Any, interactive: bool) -> Any:
        endpoint = ffi.new("allblue_endpoint_t *")
        endpoint.struct_size = ffi.sizeof(endpoint[0])
        endpoint.kind, endpoint.options = kind, typed
        options = ffi.new("allblue_open_options_t *")
        options.struct_size = ffi.sizeof(options[0])
        options.interactive, options.control = interactive, self.handle
        channel = ffi.new("allblue_channel_t **")
        check(native().allblue_open_with_options(endpoint, options, channel))
        return channel[0]
