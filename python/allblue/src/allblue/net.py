from __future__ import annotations

import asyncio
import ctypes as C
from typing import Any

from . import _net_abi as abi
from ._cdefs import ffi
from .channel import AsyncChannel, Channel, open_cancellable, _milliseconds
from .endpoints import ALLBlueDevice
from .errors import check
from .net_types import (NetDetail, NetDiscoveryOptions, NetProtocol, NetworkBinding,
                        TcpEndpoint, UdpEndpoint, WifiHotspotConfig)
from .open_retry import _OpenControl
from .types import Transport
from .watcher import DeviceWatcher, _Inbox


def _encode(value: str | None) -> bytes | None:
    if value is None:
        return None
    if "\0" in value:
        raise ValueError("Embedded NUL in native string")
    return value.encode()


def _decode(value: bytes | None) -> str | None:
    return value.decode() if value is not None else None


def _uint(value: int, bits: int) -> int:
    if not 0 <= value < 1 << bits:
        raise ValueError(f"{value} does not fit an unsigned {bits}-bit field")
    return value


def _bind(b: NetworkBinding | None) -> Any:
    if b is None:
        return None
    return C.pointer(abi.Binding(_encode(b.interface_name), _uint(b.interface_index, 32),
                                 _encode(b.local_ip), _uint(b.network_handle, 64)))


def _binding(b: abi.Binding) -> NetworkBinding:
    return NetworkBinding(_decode(b.interface_name), b.interface_index, _decode(b.local_ip),
                          b.network_handle)


def native_wifi(config: WifiHotspotConfig, token: Any = None) -> abi.Config:
    return abi.Config(C.sizeof(abi.Config), _encode(config.ssid), config.match,
                      not config.join_once, config.security, _encode(config.passphrase),
                      _uint(_milliseconds(config.timeout), 32), token)


def open_tcp(ep: TcpEndpoint) -> Channel:
    return _open_tcp(ep, _OpenControl(None), False)


def _open_tcp(ep: TcpEndpoint, control: _OpenControl, interactive: bool) -> Channel:
    k = ep.keepalive
    size_bits = 8 * C.sizeof(C.c_size_t)
    opts = abi.Tcp(C.sizeof(abi.Tcp), _encode(ep.host), _uint(ep.port, 16), not ep.nodelay,
                   k is None, _uint(_milliseconds(ep.connect_timeout), 32),
                   _uint(k.idle_seconds, 32) if k else 0, _uint(k.interval_seconds, 32) if k else 0,
                   _uint(k.retries, 32) if k else 0, _uint(ep.recv_buffer_size, size_bits),
                   _uint(ep.send_buffer_size, size_bits), _bind(ep.bind),
                   _uint(ep.read_buffer_capacity, size_bits), ep.overflow_policy,
                   C.pointer(native_wifi(ep.wifi)) if ep.wifi else None)
    return Channel(control.open(5, ffi.cast("void *", C.addressof(opts)), interactive))


def open_udp(ep: UdpEndpoint) -> Channel:
    return _open_udp(ep, _OpenControl(None), False)


def _open_udp(ep: UdpEndpoint, control: _OpenControl, interactive: bool) -> Channel:
    opts = abi.Udp(C.sizeof(abi.Udp), _encode(ep.remote_host), _uint(ep.remote_port, 16),
                   _uint(ep.local_port, 16), _uint(ep.max_datagram_size, 16), ep.broadcast,
                   _encode(ep.multicast_group), _bind(ep.bind),
                   C.pointer(native_wifi(ep.wifi)) if ep.wifi else None)
    return Channel(control.open(6, ffi.cast("void *", C.addressof(opts)), interactive))


def discover_net(options: NetDiscoveryOptions) -> DeviceWatcher:
    probes = (abi.Probe * len(options.udp_probes))(*(
        abi.Probe(p.target, _encode(p.host), _uint(p.port, 16), _uint(p.response_port if p.local_port is None else p.local_port, 16),
                  _uint(_milliseconds(p.interval), 32), C.cast(C.c_char_p(p.payload), C.c_void_p),
                  len(p.payload)) for p in options.udp_probes))
    services = (C.c_char_p * len(options.mdns_service_types))(*map(_encode, options.mdns_service_types))
    candidates = (abi.Candidate * len(options.tcp_candidates))(*(
        abi.Candidate(_encode(host), _uint(port, 16)) for host, port in options.tcp_candidates))
    opts = abi.Options(C.sizeof(abi.Options), _bind(options.bind), probes, len(probes),
                       services, len(services), candidates, len(candidates),
                       _encode(options.mdns_destination), not options.deduplicate_responses)
    box: _Inbox[ALLBlueDevice] = _Inbox()

    def found(pointer: Any, ctx: Any) -> None:
        d = pointer.contents
        records = tuple((r.key.decode(), C.string_at(r.value, r.length))
                        for r in d.txt_records[:d.txt_count]) if d.txt_count else ()
        detail = NetDetail(d.host.decode(), d.port, NetProtocol(d.protocol), _binding(d.bind),
                           _decode(d.hostname), _decode(d.service_type), records,
                           C.string_at(d.raw_probe_response, d.raw_probe_length),
                           _decode(lib.allblue_net_service_instance_name(pointer)))
        identifier = f"{detail.protocol.name.lower()}://{detail.host}:{detail.port}"
        box.push(ALLBlueDevice(identifier, detail.service_instance_name or detail.hostname, Transport.NET, detail))

    callback = abi.Found(found)
    out = C.c_void_p()
    lib = abi.library()
    check(lib.allblue_discover_net(C.byref(opts), callback, None, C.byref(out)))
    return DeviceWatcher(box, lambda: lib.allblue_discover_stop(out), (callback,))


async def async_open_tcp(ep: TcpEndpoint) -> AsyncChannel:
    return await open_cancellable(lambda: open_tcp(ep))


async def async_open_udp(ep: UdpEndpoint) -> AsyncChannel:
    return await open_cancellable(lambda: open_udp(ep))


async def async_discover_net(options: NetDiscoveryOptions) -> DeviceWatcher:
    return await asyncio.to_thread(discover_net, options)
