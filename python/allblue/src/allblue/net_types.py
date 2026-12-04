from __future__ import annotations

from dataclasses import dataclass
from enum import IntEnum


from .types import OverflowPolicy


class NetProtocol(IntEnum):
    TCP = 0
    UDP = 1


@dataclass(frozen=True)
class NetInfo:
    local_ip: str | None
    local_port: int | None
    remote_ip: str | None
    remote_port: int | None
    local_scope_id: int = 0
    remote_scope_id: int = 0


@dataclass(frozen=True)
class NetworkBinding:
    interface_name: str | None = None
    interface_index: int = 0
    local_ip: str | None = None
    network_handle: int = 0


class InterfaceKind(IntEnum):
    UNKNOWN = 0
    WIFI = 1
    ETHERNET = 2
    CELLULAR = 3
    LOOPBACK = 4
    TUNNEL = 5


@dataclass(frozen=True)
class NetInterface:
    bind: NetworkBinding
    prefix_len: int
    kind: InterfaceKind


@dataclass(frozen=True)
class TcpKeepalive:
    idle_seconds: int = 0
    interval_seconds: int = 0
    retries: int = 0


@dataclass(frozen=True)
class TcpEndpoint:
    host: str
    port: int
    bind: NetworkBinding | None = None
    connect_timeout: float = 0
    nodelay: bool = True
    keepalive: TcpKeepalive | None = TcpKeepalive()
    recv_buffer_size: int = 0
    send_buffer_size: int = 0
    read_buffer_capacity: int = 0
    overflow_policy: OverflowPolicy = OverflowPolicy.DEFAULT
    wifi: WifiHotspotConfig | None = None


@dataclass(frozen=True)
class UdpEndpoint:
    remote_host: str = ""
    remote_port: int = 0
    bind: NetworkBinding | None = None
    local_port: int = 0
    max_datagram_size: int = 0
    broadcast: bool = False
    multicast_group: str | None = None
    wifi: WifiHotspotConfig | None = None


@dataclass(frozen=True)
class NetDetail:
    host: str
    port: int
    protocol: NetProtocol
    bind: NetworkBinding | None = None
    hostname: str | None = None
    service_type: str | None = None
    txt_records: tuple[tuple[str, bytes], ...] = ()
    raw_probe_response: bytes = b""
    service_instance_name: str | None = None


class UdpProbeTarget(IntEnum):
    SUBNET_BROADCAST = 0
    GLOBAL_BROADCAST = 1
    MULTICAST = 2
    UNICAST = 3
    DIRECTED_BROADCAST = 4
    HOST_SWEEP = 5


@dataclass(frozen=True)
class UdpProbeSpec:
    port: int
    payload: bytes
    target: UdpProbeTarget = UdpProbeTarget.SUBNET_BROADCAST
    host: str | None = None
    interval: float = 1.0
    response_port: int = 0
    local_port: int | None = None
    start_after: float = 0
    max_hosts: int = 0


@dataclass(frozen=True)
class NetDiscoveryOptions:
    bind: NetworkBinding | None = None
    udp_probes: tuple[UdpProbeSpec, ...] = ()
    mdns_service_types: tuple[str, ...] = ()
    tcp_candidates: tuple[tuple[str, int], ...] = ()
    mdns_destination: str | None = None
    deduplicate_responses: bool = True
    stop_udp_on_first_match: bool = False


class WifiBand(IntEnum):
    UNKNOWN = 0
    BAND_2_GHZ = 1
    BAND_5_GHZ = 2
    BAND_6_GHZ = 3


class WifiRadio:
    frequency_mhz: int | None

    @property
    def band(self) -> WifiBand:
        mhz = self.frequency_mhz or 0
        if 2400 <= mhz <= 2500:
            return WifiBand.BAND_2_GHZ
        if 4900 <= mhz <= 5900:
            return WifiBand.BAND_5_GHZ
        if 5925 <= mhz <= 7125:
            return WifiBand.BAND_6_GHZ
        return WifiBand.UNKNOWN


class WifiSecurity(IntEnum):
    OPEN = 0
    WPA2_PERSONAL = 1
    WPA3_PERSONAL = 2
    UNSUPPORTED = 3


class SsidMatch(IntEnum):
    EXACT = 0
    PREFIX = 1


@dataclass(frozen=True)
class WifiAccessPoint(WifiRadio):
    ssid: str
    security: WifiSecurity
    bssid: str | None = None
    rssi_dbm: int | None = None
    frequency_mhz: int | None = None
    seen_timestamp_ms: int | None = None


@dataclass(frozen=True)
class WifiHotspotConfig:
    ssid: str
    match: SsidMatch = SsidMatch.EXACT
    passphrase: str | None = None
    security: WifiSecurity = WifiSecurity.OPEN
    join_once: bool = True
    timeout: float = 0


@dataclass(frozen=True)
class WifiHotspotInfo(WifiRadio):
    ssid: str
    prefix_len: int
    gateway_ip: str | None
    bind: NetworkBinding
    bssid: str | None = None
    rssi_dbm: int | None = None
    frequency_mhz: int | None = None
    seen_timestamp_ms: int | None = None
