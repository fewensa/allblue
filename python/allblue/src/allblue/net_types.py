from __future__ import annotations

from dataclasses import dataclass
from enum import IntEnum


class NetProtocol(IntEnum):
    TCP = 0
    UDP = 1


@dataclass(frozen=True)
class NetworkBinding:
    interface_name: str | None = None
    interface_index: int = 0
    local_ip: str | None = None
    network_handle: int = 0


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


@dataclass(frozen=True)
class UdpEndpoint:
    remote_host: str
    remote_port: int
    bind: NetworkBinding | None = None
    local_port: int = 0
    max_datagram_size: int = 0
    broadcast: bool = False
    multicast_group: str | None = None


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


class UdpProbeTarget(IntEnum):
    SUBNET_BROADCAST = 0
    GLOBAL_BROADCAST = 1
    MULTICAST = 2
    UNICAST = 3


@dataclass(frozen=True)
class UdpProbeSpec:
    port: int
    payload: bytes
    target: UdpProbeTarget = UdpProbeTarget.SUBNET_BROADCAST
    host: str | None = None
    interval: float = 1.0
    response_port: int = 0


@dataclass(frozen=True)
class NetDiscoveryOptions:
    bind: NetworkBinding | None = None
    udp_probes: tuple[UdpProbeSpec, ...] = ()
    mdns_service_types: tuple[str, ...] = ()
    tcp_candidates: tuple[tuple[str, int], ...] = ()
    mdns_destination: str | None = None


class WifiSecurity(IntEnum):
    OPEN = 0
    WPA2_PERSONAL = 1
    WPA3_PERSONAL = 2


class SsidMatch(IntEnum):
    EXACT = 0
    PREFIX = 1


@dataclass(frozen=True)
class WifiAccessPoint:
    ssid: str
    security: WifiSecurity


@dataclass(frozen=True)
class WifiHotspotConfig:
    ssid: str
    match: SsidMatch = SsidMatch.EXACT
    passphrase: str | None = None
    security: WifiSecurity = WifiSecurity.OPEN
    join_once: bool = True
    timeout: float = 0


@dataclass(frozen=True)
class WifiHotspotInfo:
    ssid: str
    prefix_len: int
    gateway_ip: str | None
    bind: NetworkBinding
