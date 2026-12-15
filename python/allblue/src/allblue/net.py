from __future__ import annotations

import asyncio
import ctypes as C
from threading import Lock
from typing import Any, Callable

from . import _net_abi as abi
from .channel import AsyncChannel, Channel, _milliseconds
from .endpoints import ALLBlueDevice
from .errors import UnsupportedError, check, status_error
from .net_types import (InterfaceKind, NetInterface, NetDetail, NetDiscoveryOptions, NetProtocol, NetworkBinding,
                         TcpEndpoint, UdpEndpoint, WifiHotspotConfig)
from .process_network import ProcessNetworkBinding as ProcessNetworkBinding
from .open_retry import OpenRetry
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


def open_tcp(ep: TcpEndpoint, *, retry: OpenRetry | None = None, interactive: bool = False) -> Channel:
    from .client import ALLBlue
    return ALLBlue.open(ep, retry=retry, interactive=interactive)


def _tcp_options(ep: TcpEndpoint) -> abi.Tcp:
    k = ep.keepalive
    size_bits = 8 * C.sizeof(C.c_size_t)
    return abi.Tcp(C.sizeof(abi.Tcp), _encode(ep.host), _uint(ep.port, 16), not ep.nodelay,
                   k is None, _uint(_milliseconds(ep.connect_timeout), 32),
                   _uint(k.idle_seconds, 32) if k else 0, _uint(k.interval_seconds, 32) if k else 0,
                   _uint(k.retries, 32) if k else 0, _uint(ep.recv_buffer_size, size_bits),
                   _uint(ep.send_buffer_size, size_bits), _bind(ep.bind),
                   _uint(ep.read_buffer_capacity, size_bits), ep.overflow_policy,
                   C.pointer(native_wifi(ep.wifi)) if ep.wifi else None)


def open_udp(ep: UdpEndpoint, *, retry: OpenRetry | None = None, interactive: bool = False) -> Channel:
    from .client import ALLBlue
    return ALLBlue.open(ep, retry=retry, interactive=interactive)


def _udp_options(ep: UdpEndpoint) -> abi.Udp:
    return abi.Udp(C.sizeof(abi.Udp), _encode(ep.remote_host), _uint(ep.remote_port, 16),
                   _uint(ep.local_port, 16), _uint(ep.max_datagram_size, 16), ep.broadcast,
                   _encode(ep.multicast_group), _bind(ep.bind),
                   C.pointer(native_wifi(ep.wifi)) if ep.wifi else None)


def interfaces() -> tuple[NetInterface, ...]:
    lib = abi.library()
    if not hasattr(lib, "allblue_net_interfaces"):
        raise UnsupportedError("The loaded native library cannot list interfaces")
    rows: list[NetInterface] = []

    @abi.InterfaceRow
    def capture(pointer: Any, _: Any) -> None:
        row = pointer.contents
        rows.append(NetInterface(_binding(row.bind), row.prefix_len, InterfaceKind(row.kind)))

    check(lib.allblue_net_interfaces(capture, None))
    return tuple(rows)


async def async_interfaces() -> tuple[NetInterface, ...]:
    return await asyncio.to_thread(interfaces)


def discover_net(options: NetDiscoveryOptions,
                 filter: Callable[[ALLBlueDevice], bool] | None = None, *,
                 interactive: bool = False) -> DeviceWatcher:
    lib = abi.library()
    start = getattr(lib, "allblue_discover_net_with_access", None)
    if start is None and interactive:
        raise UnsupportedError("The loaded native library cannot authorize network discovery")
    needs_schedule = options.stop_udp_on_first_match or any(
        p.target >= 4 or p.start_after != 0 for p in options.udp_probes)
    if needs_schedule and not hasattr(lib, "allblue_net_accept_udp"):
        raise UnsupportedError("The loaded native library cannot schedule UDP fallbacks")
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
    schedules = (abi.Schedule * len(probes))(*(
        abi.Schedule(_uint(_milliseconds(p.start_after), 32), _uint(p.max_hosts, 16))
        for p in options.udp_probes))
    opts.udp_schedules = schedules
    opts.stop_udp_on_first_match = options.stop_udp_on_first_match
    deferred = options.stop_udp_on_first_match and filter is not None
    opts.defer_udp_match = deferred

    @abi.Finished
    def finished(status: int, message: bytes | None, _: Any) -> None:
        box.complete(status_error(status, (message or b"").decode("utf-8", "replace")) if status else None)

    opts.on_finished = finished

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
    if start is None:
        check(lib.allblue_discover_net(C.byref(opts), callback, None, C.byref(out)))
    else:
        check(start(C.byref(opts), interactive, None, callback, None, C.byref(out)))
    guard = Lock()
    stopped = matched = False

    def stop() -> None:
        nonlocal stopped
        with guard:
            stopped = True
        lib.allblue_discover_stop(out)

    def accepted(device: ALLBlueDevice) -> bool:
        nonlocal matched
        if filter is not None and not filter(device):
            return False
        detail = device.detail
        if deferred and isinstance(detail, NetDetail) and detail.protocol == NetProtocol.UDP and detail.service_type is None:
            with guard:
                if stopped or matched:
                    return False
                check(lib.allblue_net_accept_udp(out))
                matched = True
        return True

    return DeviceWatcher(box, stop, (callback, finished), accepted if filter is not None else None)


async def async_open_tcp(ep: TcpEndpoint, *, retry: OpenRetry | None = None,
                         interactive: bool = False) -> AsyncChannel:
    from .client import ALLBlue
    return await ALLBlue.open_async(ep, retry=retry, interactive=interactive)


async def async_open_udp(ep: UdpEndpoint, *, retry: OpenRetry | None = None,
                         interactive: bool = False) -> AsyncChannel:
    from .client import ALLBlue
    return await ALLBlue.open_async(ep, retry=retry, interactive=interactive)


async def async_discover_net(options: NetDiscoveryOptions,
                             filter: Callable[[ALLBlueDevice], bool] | None = None, *,
                             interactive: bool = False) -> DeviceWatcher:
    from .client import ALLBlue
    return await ALLBlue.discover_async(Transport.NET, filter, net=options, interactive=interactive)
