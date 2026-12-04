"""Public channel lifecycle values and their native representations."""
from __future__ import annotations

from dataclasses import dataclass
from enum import IntEnum
from typing import Any, Callable

from ._cdefs import ffi
from .errors import StatusCode, check
from .types import Buffer, WriteMode


class DisconnectKind(IntEnum):
    LOCAL_CLOSE = 1
    DEVICE_REMOVED = 2
    BLUETOOTH_LINK_LOST = 3
    NETWORK_LOST = 4
    PEER_CLOSED = 5
    TRANSPORT_ERROR = 6
    UNKNOWN = 7


@dataclass(frozen=True)
class DisconnectReason:
    kind: DisconnectKind
    status: StatusCode | None = None
    message: str | None = None


class WriteOutcome(IntEnum):
    SUCCESS = 0
    FAILURE = 1
    CANCELLED = 2


class WriteConfirmation(IntEnum):
    DRIVER_ACCEPTED = 0
    OS_ACCEPTED = 1
    PEER_ACKNOWLEDGED = 2


@dataclass(frozen=True)
class WriteReport:
    outcome: WriteOutcome
    confirmation: WriteConfirmation
    status: StatusCode
    confirmed_bytes: int
    submitted_unknown_bytes: int | None
    unsubmitted_bytes: int
    observes_submission: bool


def terminal_reason(lib: Any, ptr: Any) -> DisconnectReason | None:
    result = ffi.new("int32_t *")
    check(lib.allblue_channel_disconnect_reason(ptr, result))
    if not result[0]:
        return None
    kind = DisconnectKind(result[0])
    status = lib.allblue_channel_disconnect_diagnostic(ptr)
    if not status:
        return DisconnectReason(kind)
    message = ffi.string(lib.allblue_last_error_message()).decode("utf-8", "replace")
    return DisconnectReason(kind, StatusCode(status), message)


def prepare(lib: Any, ptr: Any) -> Any:
    slot = ffi.new("allblue_prepared_write_t **")
    check(lib.allblue_channel_prepare_write(ptr, slot))
    def release(ticket: Any, keepalive: Any = ptr) -> None:
        # Keep the managed channel and its callback pins alive until the ticket is released.
        lib.allblue_prepared_write_free(ticket)
    return ffi.gc(slot[0], release)


def execute(lib: Any, ticket: Any, data: Buffer, mode: WriteMode,
            on_submitted: Callable[[], None] | None, *, raise_status: bool = False,
            characteristic_uuid: str | None = None, with_response: bool | None = None) -> WriteReport:
    errors: list[BaseException] = []
    def notify(_: Any) -> None:
        try:
            if on_submitted is not None:
                on_submitted()
        except BaseException as exc:
            errors.append(exc)

    view = ffi.from_buffer("const uint8_t[]", data)
    callback = ffi.callback("allblue_write_submitted_fn", notify) if on_submitted is not None else ffi.NULL
    out = ffi.new("allblue_write_report_t *")
    out.struct_size = ffi.sizeof(out[0])
    try:
        if characteristic_uuid is None and with_response is None:
            check(lib.allblue_prepared_write_report(ticket, view, len(view), mode, callback, ffi.NULL, out))
        else:
            if characteristic_uuid is not None and "\0" in characteristic_uuid:
                raise ValueError("Embedded NUL in characteristic UUID")
            check(lib.allblue_ble_prepared_write_report(ticket,
                  ffi.NULL if characteristic_uuid is None else characteristic_uuid.encode(),
                  -1 if with_response is None else int(with_response), mode, view, len(view), callback, ffi.NULL, out))
        if errors:
            raise errors[0]
        if raise_status:
            check(out.status)
        unknown = int(out.submitted_unknown_bytes)
        return WriteReport(WriteOutcome(out.outcome), WriteConfirmation(out.confirmation), StatusCode(out.status),
                           out.confirmed_bytes, None if unknown == int(ffi.cast("size_t", -1)) else unknown,
                           out.unsubmitted_bytes, bool(out.observes_submission))
    finally:
        ffi.release(ticket)
