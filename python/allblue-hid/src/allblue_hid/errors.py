import asyncio

from ._cdefs import ffi
from ._loader import native


class ALLBlueCancelledError(asyncio.CancelledError):
    code = -11


def _check(status: int) -> None:
    if status:
        error = {-1: ValueError, -2: FileNotFoundError, -3: PermissionError,
                 -4: TimeoutError, -5: ConnectionError, -6: ValueError,
                 -7: NotImplementedError, -8: BlockingIOError, ALLBlueCancelledError.code: ALLBlueCancelledError}.get(status, OSError)
        message = ffi.string(native().allblue_hid_last_error_message())
        raise error(message.decode("utf-8", "replace"))
