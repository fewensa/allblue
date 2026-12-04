from __future__ import annotations

from dataclasses import dataclass, field
from typing import Literal, Union

from .custom import CustomEndpoint
from .net_types import NetDetail, NetProtocol, TcpEndpoint, UdpEndpoint
from .types import (BleServiceSelectionOrder, ZeroLengthInPolicy, OverflowPolicy, BleProfile, CustomFlowConfig, SerialFlowControl, SerialParity,
                    Transport, UsbBackend, WriteMode, WriteWithResponse)


@dataclass(frozen=True)
class BleUuidMatch:
    kind: Literal["exact", "prefix", "pattern"]
    value: str

    @staticmethod
    def exact(value: str) -> BleUuidMatch:
        return BleUuidMatch("exact", value)

    @staticmethod
    def prefix(value: str) -> BleUuidMatch:
        return BleUuidMatch("prefix", value)

    @staticmethod
    def pattern(value: str) -> BleUuidMatch:
        return BleUuidMatch("pattern", value)


@dataclass(frozen=True)
class BleProfileCandidate:
    service: BleUuidMatch
    write: BleUuidMatch
    notify: BleUuidMatch | None = None
    flow: BleUuidMatch | None = None


@dataclass(frozen=True)
class BleEndpoint:
    device_id: str
    profile: BleProfile = BleProfile.AUTO
    service_uuid: str | None = None
    write_uuid: str | None = None
    notify_uuid: str | None = None
    flow_uuid: str | None = None
    write_with_response: WriteWithResponse = WriteWithResponse.AUTO
    write_mode: WriteMode = WriteMode.DEFAULT
    override_chunk_size: int = 0
    custom_flow: CustomFlowConfig | None = None
    connect_timeout: float = 0
    ring_capacity: int = 0
    service_selection_order: BleServiceSelectionOrder = BleServiceSelectionOrder.AUTO
    preferred_mtu: int | None = None
    write_stall_timeout: float = 0
    ivt_fallback_on_credit_timeout: bool = False
    profile_candidates: tuple[BleProfileCandidate, ...] = ()
    inter_chunk_delay: float = 0

    def __post_init__(self) -> None:
        if self.preferred_mtu is not None and not 23 <= self.preferred_mtu <= 517:
            raise ValueError("preferred_mtu must be between 23 and 517")


@dataclass(frozen=True)
class ClassicEndpoint:
    device_id: str
    spp_uuid: str | None = None
    mfi_protocol: str | None = None
    secure: bool = True
    connect_timeout: float = 0
    ring_capacity: int = 0
    overflow_policy: OverflowPolicy = OverflowPolicy.DEFAULT
    read_buffer_capacity: int | None = None
    rfcomm_channel: int | None = None

    def __post_init__(self) -> None:
        if self.rfcomm_channel is not None and (
            type(self.rfcomm_channel) is not int or not 1 <= self.rfcomm_channel <= 30
        ):
            raise ValueError("rfcomm_channel must be in the range 1 through 30")


@dataclass(frozen=True)
class UsbEndpoint:
    vid: int
    pid: int
    serial_number: str | None = None
    interface_number: int = -1
    in_endpoint: int = -1
    out_endpoint: int = -1
    backend: UsbBackend = UsbBackend.AUTO
    android_fd: int = -1
    open_timeout: float = 0
    ring_capacity: int = 0
    device_id: str | None = None
    configuration_value: int | None = None
    alternate_setting: int | None = None
    detach_kernel_driver: bool | None = None
    zero_length_in_policy: ZeroLengthInPolicy = ZeroLengthInPolicy.IGNORE


@dataclass(frozen=True)
class SerialEndpoint:
    path: str
    baud_rate: int = 115200
    data_bits: int = 8
    parity: SerialParity = SerialParity.NONE
    stop_bits: int = 1
    flow_control: SerialFlowControl = SerialFlowControl.NONE
    android_fd: int = -1
    vid: int = 0
    pid: int = 0
    ring_capacity: int = 0


Endpoint = Union[CustomEndpoint, BleEndpoint, ClassicEndpoint, UsbEndpoint, SerialEndpoint, TcpEndpoint, UdpEndpoint]


@dataclass(frozen=True)
class BleManufacturerRecord:
    company_id: int
    data: bytes


@dataclass(frozen=True)
class BleDetail:
    rssi: int
    connectable: bool
    manufacturer_company_id: int
    manufacturer_data: bytes
    service_uuids: tuple[str, ...]
    local_name: str | None = None
    address: str | None = None
    tx_power_dbm: int | None = None
    service_data: dict[str, bytes] = field(default_factory=dict, hash=False)
    manufacturer_records: tuple[BleManufacturerRecord, ...] = ()


@dataclass(frozen=True)
class ClassicDetail:
    paired: bool
    rssi: int
    service_uuids: tuple[str, ...]


@dataclass(frozen=True)
class UsbDetail:
    vid: int
    pid: int
    interface_number: int
    serial_number: str | None


@dataclass(frozen=True)
class SerialDetail:
    path: str
    vid: int
    pid: int
    serial_number: str | None


DeviceDetail = Union[BleDetail, ClassicDetail, UsbDetail, SerialDetail, NetDetail]


@dataclass(frozen=True)
class ALLBlueDevice:
    id: str
    name: str | None
    transport: Transport
    detail: DeviceDetail

    def to_endpoint(self) -> Endpoint:
        detail = self.detail
        if isinstance(detail, BleDetail):
            return BleEndpoint(self.id)
        if isinstance(detail, ClassicDetail):
            return ClassicEndpoint(self.id)
        if isinstance(detail, UsbDetail):
            return UsbEndpoint(detail.vid, detail.pid, detail.serial_number, detail.interface_number,
                               device_id=self.id)
        if isinstance(detail, NetDetail):
            if detail.protocol == NetProtocol.TCP:
                return TcpEndpoint(detail.host, detail.port, detail.bind)
            return UdpEndpoint(detail.host, detail.port, detail.bind)
        return SerialEndpoint(detail.path, vid=detail.vid, pid=detail.pid)
