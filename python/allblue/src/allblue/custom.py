"""Public contract for a driver backed by an existing connection."""
from __future__ import annotations

from abc import ABC, abstractmethod
from dataclasses import dataclass
from enum import IntEnum
from threading import RLock
from typing import Any, Protocol, TYPE_CHECKING, Union

from ._cdefs import ffi
from ._loader import native
from .channel_lifecycle import DisconnectKind, WriteConfirmation
from .errors import DisconnectedError, StatusCode, check
from .types import Buffer, WriteMode

if TYPE_CHECKING:
    from .ble import BleMtu, BleProfileInfo


class DriverOwnership(IntEnum):
    BORROWED = 0
    TRANSFERRED = 1


class DriverFraming(IntEnum):
    STREAM = 0
    DATAGRAM = 1


@dataclass(frozen=True)
class DriverWriteResult:
    confirmed_bytes: int
    status: StatusCode = StatusCode.OK
    delivery_unknown: bool = False


class DriverWriteControl:
    """A packet's cancellation and submission hooks are valid until write_packet returns."""

    def __init__(self, pointer: Any) -> None:
        self._ptr = pointer
        self._lock = RLock()

    def _expire(self) -> None:
        with self._lock:
            self._ptr = None

    @property
    def cancelled(self) -> bool:
        with self._lock:
            return self._ptr is None or bool(self._ptr.is_cancelled(self._ptr.context))

    def submitted(self) -> None:
        with self._lock:
            if self._ptr is None:
                raise RuntimeError("Write callback has returned")
            if self._ptr.submitted:
                self._ptr.submitted(self._ptr.context)


class DriverSink:
    """One attachment. Retained sinks reject calls after detachment."""

    def __init__(self, pointer: Any) -> None:
        self._lib = native()
        self._ptr = ffi.gc(pointer, self._lib.allblue_custom_sink_free)

    def _live(self) -> Any:
        ptr = self._ptr
        if ptr is None:
            raise DisconnectedError("Driver sink detached")
        return ptr

    def push_data(self, data: Buffer) -> None:
        buf = ffi.from_buffer("const uint8_t[]", data)
        self._lib.allblue_custom_sink_push_data(self._live(), buf, len(buf))

    def push_flow_control(self, data: Buffer) -> None:
        buf = ffi.from_buffer("const uint8_t[]", data)
        self._lib.allblue_custom_sink_push_flow_control(self._live(), buf, len(buf))

    def notify_write_ready(self) -> None:
        self._lib.allblue_custom_sink_notify_write_ready(self._live())

    def disconnect(self, kind: DisconnectKind) -> None:
        check(self._lib.allblue_custom_sink_disconnect(self._live(), kind))


class CustomGatt(Protocol):
    observes_mtu: bool

    def profile_info(self) -> BleProfileInfo: ...
    def read_value(self, characteristic_uuid: str, service_uuid: str | None, timeout: float) -> bytes: ...
    def mtu(self, peer_limit: int | None) -> BleMtu: ...


class CustomDriver(ABC):
    """Implement packet output and attachment. The default driver is a ready byte stream."""

    framing = DriverFraming.STREAM
    confirmation = WriteConfirmation.DRIVER_ACCEPTED
    observes_submission = False
    gatt: CustomGatt | None = None

    @abstractmethod
    def attach(self, sink: DriverSink) -> None:
        raise NotImplementedError

    @abstractmethod
    def detach(self, sink: DriverSink) -> None:
        raise NotImplementedError

    @property
    @abstractmethod
    def max_packet_size(self) -> int:
        raise NotImplementedError

    @property
    def write_ready(self) -> bool:
        return True

    @abstractmethod
    def write_packet(self, data: bytes, control: DriverWriteControl) -> Union[int, DriverWriteResult]:
        raise NotImplementedError

    def close(self) -> None:
        raise NotImplementedError


@dataclass(frozen=True)
class CustomEndpoint:
    driver: CustomDriver
    ownership: DriverOwnership = DriverOwnership.BORROWED
    read_buffer_capacity: int = 0
    write_mode: WriteMode = WriteMode.DEFAULT
