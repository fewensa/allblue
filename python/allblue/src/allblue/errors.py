import asyncio
import builtins
from typing import Awaitable, Callable, TypeVar
from enum import IntEnum

from ._cdefs import ffi
from ._loader import native


class StatusCode(IntEnum):
    OK = 0
    INVALID_ARG = -1
    NOT_FOUND = -2
    PERMISSION = -3
    TIMEOUT = -4
    DISCONNECTED = -5
    PACKET_TOO_BIG = -6
    UNSUPPORTED = -7
    BUSY = -8
    IO = -9
    INTERNAL = -10
    CANCELLED = -11


ErrorCode = StatusCode


class ALLBlueError(Exception):
    """Native channel or discovery operation failed."""


class ALLBlueCancelledError(ALLBlueError, asyncio.CancelledError):
    code = StatusCode.CANCELLED


T = TypeVar("T")


async def cancellable(operation: Awaitable[T]) -> T:
    try:
        return await operation
    except ALLBlueCancelledError:
        raise
    except asyncio.CancelledError as exc:
        raise ALLBlueCancelledError(*exc.args) from exc


async def _start_cancellable(start: Callable[[], T], close: Callable[[T], None]) -> T:
    task = asyncio.create_task(asyncio.to_thread(start))
    try:
        return await cancellable(asyncio.shield(task))
    except asyncio.CancelledError:
        def discard(done: asyncio.Task[T]) -> None:
            if not done.cancelled() and done.exception() is None:
                close(done.result())
        task.add_done_callback(discard)
        raise


class InvalidArgError(ALLBlueError, ValueError):
    pass


class NotFoundError(ALLBlueError, FileNotFoundError):
    pass


class PermissionError(ALLBlueError, builtins.PermissionError):
    pass


class TimeoutError(ALLBlueError, builtins.TimeoutError):
    pass


class DisconnectedError(ALLBlueError, ConnectionError):
    pass


class PacketTooBigError(ALLBlueError, ValueError):
    pass


class UnsupportedError(ALLBlueError, NotImplementedError):
    pass


class BusyError(ALLBlueError, BlockingIOError):
    pass


class IoError(ALLBlueError, OSError):
    pass


class InternalError(ALLBlueError, RuntimeError):
    pass


ALLBlueInvalidArgError = InvalidArgError
ALLBlueNotFoundError = NotFoundError
ALLBluePermissionError = PermissionError
ALLBlueTimeoutError = TimeoutError
ALLBlueDisconnectedError = DisconnectedError
ALLBluePacketTooBigError = PacketTooBigError
ALLBlueUnsupportedError = UnsupportedError
ALLBlueBusyError = BusyError
ALLBlueIOError = IoError
ALLBlueInternalError = InternalError

_ERRORS: dict[int, type[ALLBlueError]] = {
    StatusCode.INVALID_ARG: InvalidArgError,
    StatusCode.NOT_FOUND: NotFoundError,
    StatusCode.PERMISSION: PermissionError,
    StatusCode.TIMEOUT: TimeoutError,
    StatusCode.DISCONNECTED: DisconnectedError,
    StatusCode.PACKET_TOO_BIG: PacketTooBigError,
    StatusCode.UNSUPPORTED: UnsupportedError,
    StatusCode.BUSY: BusyError,
    StatusCode.IO: IoError,
    StatusCode.CANCELLED: ALLBlueCancelledError,
    StatusCode.INTERNAL: InternalError,
}


def status_error(status: int, message: str) -> ALLBlueError:
    return _ERRORS.get(status, ALLBlueError)(message)


def check(status: int) -> None:
    if status:
        message = ffi.string(native().allblue_last_error_message()).decode("utf-8", "replace")
        raise status_error(status, message)
