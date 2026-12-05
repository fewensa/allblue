"""Silent readiness and explicit authorization for native ALLBlue endpoints."""
from __future__ import annotations

import asyncio
import os
from dataclasses import dataclass, field, replace
from enum import IntEnum
from typing import Any, BinaryIO

from ._cdefs import ffi
from ._loader import native
from .custom import CustomEndpoint
from .endpoints import BleEndpoint, ClassicEndpoint, Endpoint, SerialEndpoint, UsbEndpoint
from .errors import InternalError, InvalidArgError, UnsupportedError, _start_cancellable, check
from .open_retry import OpenRetry, _OpenControl
from .pairing import PairingHandler, _PairingDialog
from .types import Transport


class AccessStatus(IntEnum):
    READY = 0
    PERMISSION_NEEDED = 1
    SELECTION_NEEDED = 2
    PAIRING_NEEDED = 3
    POWERED_OFF = 4
    DENIED = 5
    UNSUPPORTED = 6
    REQUIRES_OPERATION = 7
    UNKNOWN = 8
    CANCELLED = 9
    TIMEOUT = 10
    MISSING_CONFIGURATION = 11
    UNAVAILABLE = 12


class AccessOperation(IntEnum):
    DISCOVER = 1
    OPEN = 2
    SELECT = 3
    PAIR = 4
    LOCAL_NETWORK = 5


@dataclass(frozen=True)
class AccessRequest:
    operation: AccessOperation
    transport: Transport = Transport.ALL
    endpoint: Endpoint | None = None
    handler: PairingHandler | None = None

    @classmethod
    def discover(cls, transport: Transport = Transport.ALL) -> AccessRequest:
        return cls(AccessOperation.DISCOVER, transport)

    @classmethod
    def local_network(cls) -> AccessRequest:
        """Check or request the host's Local Network access without a target."""
        return cls(AccessOperation.LOCAL_NETWORK)

    @classmethod
    def open(cls, endpoint: Endpoint) -> AccessRequest:
        return cls(AccessOperation.OPEN, endpoint=endpoint)

    @classmethod
    def select(cls, template: Endpoint) -> AccessRequest:
        return cls(AccessOperation.SELECT, endpoint=template)

    @classmethod
    def pair(cls, endpoint: ClassicEndpoint, *, handler: PairingHandler | None = None) -> AccessRequest:
        return cls(AccessOperation.PAIR, endpoint=endpoint, handler=handler)


@dataclass(frozen=True)
class AccessResult:
    status: AccessStatus
    endpoint: Endpoint | None = None
    _descriptor: BinaryIO | None = field(default=None, repr=False, compare=False)
    message: str | None = None

    def close(self) -> None:
        """Release any owned descriptor after opening the prepared endpoint."""
        if self._descriptor is not None:
            self._descriptor.close()


def _text(string: Any) -> str | None:
    return ffi.string(string).decode("utf-8") if string else None


def _access_descriptor(native: int) -> BinaryIO | None:
    if native < 0:
        return None
    fd = os.dup(native)
    try:
        return os.fdopen(fd, "rb")
    except BaseException:
        os.close(fd)
        raise


def _resolve(original: Endpoint, options: Any) -> tuple[Endpoint, BinaryIO | None]:
    # Keep the caller's endpoint settings and copy the resolved identity before
    # freeing the native result. Duplicate its descriptor if access exported one.
    if isinstance(original, BleEndpoint):
        raw = ffi.cast("const allblue_ble_open_opts_t *", options)
        return replace(original, device_id=_text(raw.device_id) or ""), None
    if isinstance(original, ClassicEndpoint):
        raw = ffi.cast("const allblue_classic_open_opts_t *", options)
        return replace(original, device_id=_text(raw.device_id) or "", mfi_protocol=_text(raw.mfi_protocol)), None
    if isinstance(original, UsbEndpoint):
        raw = ffi.cast("const allblue_usb_open_opts_t *", options)
        identity = {"device_id": _text(raw.device_id)}
    elif isinstance(original, SerialEndpoint):
        raw = ffi.cast("const allblue_serial_open_opts_t *", options)
        identity = {"path": _text(raw.path) or ""}
    else:
        return original, None
    descriptor = _access_descriptor(raw.android_fd)
    return replace(original, **identity, android_fd=descriptor.fileno() if descriptor else -1), descriptor


def _evaluate(request: AccessRequest, interactive: bool, control: _OpenControl | None,
              dialog: _PairingDialog | None = None) -> AccessResult:
    from .client import _native_endpoint

    targetless = request.operation in (AccessOperation.DISCOVER, AccessOperation.LOCAL_NETWORK)
    if targetless != (request.endpoint is None):
        raise InvalidArgError("Access request does not match the endpoint")
    if isinstance(request.endpoint, CustomEndpoint):
        return AccessResult(AccessStatus.UNSUPPORTED)

    descriptor = ffi.NULL
    kind = None
    if request.endpoint is not None:
        kind, typed, _pins, _flow_pins = _native_endpoint(request.endpoint)
        descriptor = ffi.new("allblue_endpoint_t *", [ffi.sizeof("allblue_endpoint_t"), kind, typed])
    raw = ffi.new("allblue_access_request_t *", [
        ffi.sizeof("allblue_access_request_t"), request.operation, request.transport, descriptor, control.handle if control else ffi.NULL
    ])
    out = ffi.new("allblue_access_result_t **")
    lib = native()
    if dialog is not None:
        try:
            check(lib.allblue_request_access_with_pairing_dialog(raw, dialog.handle, out))
        except UnsupportedError:
            return AccessResult(AccessStatus.UNSUPPORTED)
    else:
        evaluate = lib.allblue_request_access if interactive else lib.allblue_access_status
        check(evaluate(raw, out))
    if not out[0]:
        raise InternalError("Missing native access result")
    try:
        try:
            status = AccessStatus(lib.allblue_access_result_status(out[0]))
        except ValueError:
            status = AccessStatus.UNKNOWN
        target = lib.allblue_access_result_endpoint(out[0])
        endpoint, descriptor = None, None
        if status == AccessStatus.READY and target:
            if request.endpoint is None or target.kind != kind or not target.options:
                raise InternalError("Invalid native access endpoint")
            endpoint, descriptor = _resolve(request.endpoint, target.options)
        get_message = getattr(lib, "allblue_access_result_message", None)
        message = _text(get_message(out[0])) if get_message is not None else None
        return AccessResult(status, endpoint, descriptor, message)
    finally:
        lib.allblue_access_result_free(out[0])


def _control(timeout: float | None) -> _OpenControl:
    return _OpenControl(None if timeout is None else OpenRetry(1, 0, timeout))


def access_status(request: AccessRequest, *, timeout: float | None = None) -> AccessResult:
    """Read readiness without prompting, selecting or pairing."""
    return _evaluate(request, False, _control(timeout))


def request_access(request: AccessRequest, *, timeout: float | None = None) -> AccessResult:
    """Allow platform interaction for this specific request."""
    if request.handler is None:
        return _evaluate(request, True, _control(timeout))
    dialog = _pairing_dialog(request, timeout)
    return dialog.run(lambda: _evaluate(request, True, None, dialog), request.handler)


async def _evaluate_async(request: AccessRequest, interactive: bool, timeout: float | None) -> AccessResult:
    control = _control(timeout)
    try:
        return await _start_cancellable(
            lambda: _evaluate(request, interactive, control), AccessResult.close
        )
    except asyncio.CancelledError:
        control.cancel()
        raise


async def access_status_async(request: AccessRequest, *, timeout: float | None = None) -> AccessResult:
    return await _evaluate_async(request, False, timeout)


async def request_access_async(request: AccessRequest, *, timeout: float | None = None) -> AccessResult:
    if request.handler is None:
        return await _evaluate_async(request, True, timeout)
    dialog = _pairing_dialog(request, timeout)
    loop = asyncio.get_running_loop()
    handler = request.handler
    try:
        return await _start_cancellable(
            lambda: dialog.run(lambda: _evaluate(request, True, None, dialog), handler, loop),
            AccessResult.close,
        )
    except asyncio.CancelledError:
        dialog.cancel()
        raise


def _pairing_dialog(request: AccessRequest, timeout: float | None) -> _PairingDialog:
    if request.operation != AccessOperation.PAIR or not isinstance(request.endpoint, ClassicEndpoint):
        raise InvalidArgError("A pairing handler requires a Classic Pair access request")
    limit = OpenRetry(1, 0, 30 if timeout is None else timeout)
    from .channel import _milliseconds
    return _PairingDialog(_milliseconds(limit.timeout))
