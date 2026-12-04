"""Silent readiness and explicit authorization for native ALLBlue endpoints."""
from __future__ import annotations

import asyncio
from dataclasses import dataclass, replace
from enum import IntEnum
from typing import Any

from ._cdefs import ffi
from ._loader import native
from .endpoints import BleEndpoint, ClassicEndpoint, Endpoint, SerialEndpoint, UsbEndpoint
from .errors import InternalError, InvalidArgError, cancellable, check
from .open_retry import OpenRetry, _OpenControl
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


@dataclass(frozen=True)
class AccessRequest:
    operation: AccessOperation
    transport: Transport = Transport.ALL
    endpoint: Endpoint | None = None

    @classmethod
    def discover(cls, transport: Transport = Transport.ALL) -> AccessRequest:
        return cls(AccessOperation.DISCOVER, transport)

    @classmethod
    def open(cls, endpoint: Endpoint) -> AccessRequest:
        return cls(AccessOperation.OPEN, endpoint=endpoint)

    @classmethod
    def select(cls, template: Endpoint) -> AccessRequest:
        return cls(AccessOperation.SELECT, endpoint=template)

    @classmethod
    def pair(cls, endpoint: ClassicEndpoint) -> AccessRequest:
        return cls(AccessOperation.PAIR, endpoint=endpoint)


@dataclass(frozen=True)
class AccessResult:
    status: AccessStatus
    endpoint: Endpoint | None = None


def _text(string: Any) -> str | None:
    return ffi.string(string).decode("utf-8") if string else None


def _resolve(original: Endpoint, options: Any) -> Endpoint:
    # Preserve the input's settings and caller-owned descriptor; only the resolved
    # identity and MFi protocol can change. Copy those before freeing the result.
    if isinstance(original, BleEndpoint):
        raw = ffi.cast("const allblue_ble_open_opts_t *", options)
        return replace(original, device_id=_text(raw.device_id) or "")
    if isinstance(original, ClassicEndpoint):
        raw = ffi.cast("const allblue_classic_open_opts_t *", options)
        return replace(original, device_id=_text(raw.device_id) or "", mfi_protocol=_text(raw.mfi_protocol))
    if isinstance(original, UsbEndpoint):
        raw = ffi.cast("const allblue_usb_open_opts_t *", options)
        return replace(original, device_id=_text(raw.device_id))
    if isinstance(original, SerialEndpoint):
        raw = ffi.cast("const allblue_serial_open_opts_t *", options)
        return replace(original, path=_text(raw.path) or "")
    return original


def _evaluate(request: AccessRequest, interactive: bool, control: _OpenControl) -> AccessResult:
    from .client import _native_endpoint

    descriptor = ffi.NULL
    kind = None
    if request.endpoint is not None:
        kind, typed, _pins, _flow_pins = _native_endpoint(request.endpoint)
        descriptor = ffi.new("allblue_endpoint_t *", [ffi.sizeof("allblue_endpoint_t"), kind, typed])
    if (request.operation == AccessOperation.DISCOVER) != (request.endpoint is None):
        raise InvalidArgError("Access request does not match the endpoint")
    raw = ffi.new("allblue_access_request_t *", [
        ffi.sizeof("allblue_access_request_t"), request.operation, request.transport, descriptor, control.handle
    ])
    out = ffi.new("allblue_access_result_t **")
    lib = native()
    evaluate = lib.allblue_request_access if interactive else lib.allblue_access_status
    check(evaluate(raw, out))
    if not out[0]:
        raise InternalError("Missing native access result")
    try:
        value = lib.allblue_access_result_status(out[0])
        status = AccessStatus(value) if value in AccessStatus._value2member_map_ else AccessStatus.UNKNOWN
        target = lib.allblue_access_result_endpoint(out[0])
        endpoint = None
        if status == AccessStatus.READY and target:
            if request.endpoint is None or target.kind != kind or not target.options:
                raise InternalError("Invalid native access endpoint")
            endpoint = _resolve(request.endpoint, target.options)
        return AccessResult(status, endpoint)
    finally:
        lib.allblue_access_result_free(out[0])


def _control(timeout: float | None) -> _OpenControl:
    return _OpenControl(None if timeout is None else OpenRetry(1, 0, timeout))


def access_status(request: AccessRequest, *, timeout: float | None = None) -> AccessResult:
    """Read readiness without prompting, selecting or pairing."""
    return _evaluate(request, False, _control(timeout))


def request_access(request: AccessRequest, *, timeout: float | None = None) -> AccessResult:
    """Allow platform interaction for this specific request."""
    return _evaluate(request, True, _control(timeout))


async def _evaluate_async(request: AccessRequest, interactive: bool, timeout: float | None) -> AccessResult:
    control = _control(timeout)
    try:
        return await cancellable(asyncio.to_thread(_evaluate, request, interactive, control))
    except asyncio.CancelledError:
        control.cancel()
        raise


async def access_status_async(request: AccessRequest, *, timeout: float | None = None) -> AccessResult:
    return await _evaluate_async(request, False, timeout)


async def request_access_async(request: AccessRequest, *, timeout: float | None = None) -> AccessResult:
    return await _evaluate_async(request, True, timeout)
