from __future__ import annotations

from dataclasses import dataclass
from enum import IntEnum
from typing import Callable, Union

Buffer = Union[bytes, bytearray, memoryview]


class PacketKind(IntEnum):
    DATA = 0
    FLOW_CONTROL = 1


class BleServiceSelectionOrder(IntEnum):
    AUTO = 0
    DECLARATION_ORDER = 1


class ZeroLengthInPolicy(IntEnum):
    IGNORE = 0
    EMIT_EMPTY_PACKET = 1
    CLOSE_STREAM = 2


class OverflowPolicy(IntEnum):
    DEFAULT = 0
    BLOCK = 1
    DROP_OLDEST = 2
    DROP_NEWEST = 3


@dataclass(frozen=True)
class ClassicDiscoveryOptions:
    include_cached: bool = True


@dataclass(frozen=True)
class Packet:
    """One incoming payload with its BLE source when available."""

    data: bytes
    service_uuid: str | None = None
    characteristic_uuid: str | None = None
    kind: PacketKind = PacketKind.DATA
    remote_ip: str | None = None
    remote_port: int | None = None
    source: str | None = None


class Transport(IntEnum):
    ALL = 0
    BLE = 1
    CLASSIC = 2
    USB = 3
    SERIAL = 4
    NET = 5


class ConnectionState(IntEnum):
    CONNECTING = 0
    CONNECTED = 1
    DISCONNECTING = 2
    DISCONNECTED = 3


class WriteMode(IntEnum):
    DEFAULT = 0
    SINGLE_PACKET = 1
    CHUNKED = 2
    IVT_FF03 = 3
    CUSTOM_FLOW = 1000


class BleProfile(IntEnum):
    AUTO = 0
    IVT_FF00 = 1
    FSC_UART = 2
    CUSTOM = 1000


class WriteWithResponse(IntEnum):
    AUTO = -1
    WITHOUT_RESPONSE = 0
    WITH_RESPONSE = 1


class UsbBackend(IntEnum):
    AUTO = 0
    USBPRINT = 1
    WINUSB = 2
    LIBUSB = 3


class SerialParity(IntEnum):
    NONE = 0
    ODD = 1
    EVEN = 2


class SerialFlowControl(IntEnum):
    NONE = 0
    RTS_CTS = 1
    XON_XOFF = 2


@dataclass(frozen=True)
class FlowDecision:
    credit_delta: int = 0
    new_mtu: int | None = None


@dataclass(frozen=True)
class CustomFlowConfig:
    parse_packet: Callable[[bytes], FlowDecision]
    initial_credits: int = 0
    initial_mtu: int = 0
