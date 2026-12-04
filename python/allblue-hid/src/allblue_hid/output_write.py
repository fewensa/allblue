from __future__ import annotations

from dataclasses import dataclass
from enum import IntEnum
from typing import Any, Callable

from ._cdefs import ffi
from .errors import ALLBlueCancelledError, _check


class HidWriteOutcome(IntEnum):
    SUCCESS = 0
    FAILURE = 1
    CANCELLED = 2


class HidWriteConfirmation(IntEnum):
    DRIVER_ACCEPTED = 0
    OS_ACCEPTED = 1


@dataclass(frozen=True)
class HidWriteReport:
    report_id: int
    outcome: HidWriteOutcome
    confirmation: HidWriteConfirmation
    confirmed_bytes: int
    submitted_unknown_bytes: int | None
    unsubmitted_bytes: int
    observes_submission: bool
    error: BaseException | None


class _PreparedOutput:
    def __init__(self, library: Any, device: Any) -> None:
        try:
            prepare = library.allblue_hid_prepare_output_write
            free = library.allblue_hid_prepared_write_free
            self._execute = library.allblue_hid_prepared_output_write_report
        except AttributeError as exc:
            raise NotImplementedError("Native HID write reporting is unavailable") from exc
        pointer = ffi.new("allblue_hid_prepared_write_t **")
        _check(prepare(device, pointer))
        self._pointer: Any | None = ffi.gc(pointer[0], free)

    def write(
        self, report_id: int, payload: bytes | bytearray | memoryview, on_submitted: Callable[[], None] | None
    ) -> HidWriteReport:
        pointer, self._pointer = self._pointer, None
        if pointer is None:
            raise ValueError("HID write ticket already executed")
        try:
            return self._write(pointer, report_id, payload, on_submitted)
        finally:
            ffi.release(pointer)

    def _write(
        self, pointer: Any, report_id: int, payload: bytes | bytearray | memoryview,
        on_submitted: Callable[[], None] | None,
    ) -> HidWriteReport:
        data = ffi.from_buffer("const uint8_t[]", payload)
        out = ffi.new("allblue_hid_write_report_t *")
        out.struct_size = ffi.sizeof(out[0])
        callback_error: BaseException | None = None
        callback = ffi.NULL
        if on_submitted is not None:
            @ffi.callback("allblue_hid_submitted_fn")
            def notify(_: Any) -> None:
                nonlocal callback_error
                try:
                    on_submitted()
                except BaseException as error:
                    callback_error = error

            callback = notify
        _check(self._execute(pointer, report_id, data, len(data), callback, ffi.NULL, out))
        if callback_error is not None:
            raise callback_error
        failure: BaseException | None = None
        try:
            _check(out.status)
        except (Exception, ALLBlueCancelledError) as error:
            failure = error
        uncertain = out.submitted_unknown_bytes
        return HidWriteReport(
            report_id, HidWriteOutcome(out.outcome), HidWriteConfirmation(out.confirmation),
            out.confirmed_bytes, None if uncertain == int(ffi.cast("size_t", -1)) else uncertain,
            out.unsubmitted_bytes, bool(out.observes_submission), failure,
        )
