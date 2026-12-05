from __future__ import annotations

import asyncio
import ctypes
from dataclasses import fields
from typing import Any, Callable, overload

from ._cdefs import ffi
from ._loader import native
from .access import access_status, access_status_async, request_access, request_access_async
from . import ble, classic
from .ble import AsyncBleChannel, BleChannel
from .custom import CustomEndpoint
from .custom_adapter import open_custom
from .channel import AsyncChannel, Channel, open_cancellable, _flow, _milliseconds
from .discovery_state import is_discovering, watch_discovery_state
from .endpoints import (ALLBlueDevice, BleDetail, BleEndpoint, ClassicDetail, ClassicEndpoint,
                        BleManufacturerRecord, BleProfileCandidate, DeviceDetail, Endpoint, SerialDetail, SerialEndpoint, UsbDetail, UsbEndpoint)
from .errors import InvalidArgError, _start_cancellable, check
from .net import _tcp_options, _udp_options, discover_net
from .open_retry import OpenRetry, _OpenControl
from .net_types import NetDiscoveryOptions, TcpEndpoint, UdpEndpoint
from .types import ClassicDiscoveryOptions, Transport
from .watcher import DeviceWatcher, _Inbox


def _text(value: Any) -> str:
    return bytes(ffi.string(value)).decode("utf-8")


def _ble_detail(item: Any, uuids: tuple[str, ...]) -> BleDetail:
    lib = native()
    data = bytes(ffi.buffer(item.manufacturer_data, item.manufacturer_data_len))
    legacy = (item.rssi, bool(item.connectable), item.manufacturer_company_id, data, uuids)
    if not hasattr(lib, "allblue_device_ble_advertisement"):
        return BleDetail(*legacy)
    ad = ffi.new("allblue_ble_advertisement_t *")
    check(lib.allblue_device_ble_advertisement(item, ad))
    service_data: dict[str, bytes] = {}
    service = ffi.new("allblue_ble_service_data_t *")
    for index in range(ad.metadata.service_data_count):
        check(lib.allblue_device_ble_service_data(item, index, service))
        key = bytes(ffi.buffer(service.uuid, service.uuid_len)).decode()
        service_data[key] = bytes(ffi.buffer(service.data, service.data_len))
    records = []
    record = ffi.new("allblue_ble_manufacturer_record_t *")
    for index in range(ad.manufacturer_record_count):
        check(lib.allblue_device_ble_manufacturer_record(item, index, record))
        records.append(BleManufacturerRecord(record.company_id, bytes(ffi.buffer(record.data, record.data_len))))
    return BleDetail(*legacy, local_name=_text(ad.metadata.local_name) if ad.metadata.local_name else None,
                     address=_text(ad.address) if ad.address else None,
                     tx_power_dbm=ad.metadata.tx_power_level if ad.metadata.has_tx_power_level else None,
                     service_data=service_data, manufacturer_records=tuple(records))


def _candidates(opts: Any, candidates: tuple[BleProfileCandidate, ...], pins: list[Any]) -> None:
    if not candidates:
        return
    array = ffi.new("allblue_ble_profile_candidate_t[]", len(candidates))
    pins.append(array)
    for index, candidate in enumerate(candidates):
        for role in ("service", "write", "notify", "flow"):
            selector = getattr(candidate, role)
            if selector is None:
                continue
            if "\0" in selector.value:
                raise ValueError(f"NUL in {role} UUID selector")
            text = ffi.new("char[]", selector.value.encode())
            pins.append(text)
            target = getattr(array[index], role)
            target.kind = ("exact", "prefix", "pattern").index(selector.kind)
            target.value = text
    opts.profile_candidates = array
    opts.profile_candidate_count = len(candidates)


def _device(item: Any) -> ALLBlueDevice:
    transport = Transport(item.transport)
    uuids = tuple(_text(item.service_uuids[i]) for i in range(item.service_uuids_len))
    serial = _text(item.serial_number) if item.serial_number else None
    detail: DeviceDetail
    if transport == Transport.BLE:
        detail = _ble_detail(item, uuids)
    elif transport == Transport.CLASSIC:
        detail = ClassicDetail(bool(item.paired), item.rssi, uuids)
    elif transport == Transport.USB:
        detail = UsbDetail(item.vid, item.pid, item.interface_number, serial)
    else:
        detail = SerialDetail(_text(item.path), item.vid, item.pid, serial)
    return ALLBlueDevice(_text(item.id), _text(item.name) if item.name else None, transport, detail)


def _discovered(item: Any, ctx: Any) -> None:
    ffi.from_handle(ctx).push(_device(item))


def _native_endpoint(endpoint: Endpoint) -> tuple[int, Any, Any, tuple[Any, ...]]:
    if isinstance(endpoint, (TcpEndpoint, UdpEndpoint)):
        if isinstance(endpoint, TcpEndpoint):
            native_options, kind = _tcp_options(endpoint), 5
        else:
            native_options, kind = _udp_options(endpoint), 6
        return kind, ffi.cast("void *", ctypes.addressof(native_options)), native_options, ()
    transports = {BleEndpoint: ("ble", 1), ClassicEndpoint: ("classic", 2),
                  UsbEndpoint: ("usb", 3), SerialEndpoint: ("serial", 4)}
    kind, wire_kind = transports[type(endpoint)]
    opts = ffi.new(f"allblue_{kind}_open_opts_t *")
    opts.struct_size = ffi.sizeof(opts[0])
    strings: list[Any] = []
    flow_pins: tuple[Any, ...] = ()
    for field in fields(endpoint):
        key = field.name
        value = getattr(endpoint, key)
        if value is None:
            continue
        if key == "profile_candidates":
            _candidates(opts, value, strings)
            continue
        if key == "custom_flow":
            flow_pins = _flow(value)
            value = flow_pins[0]
        elif isinstance(value, str):
            if "\0" in value:
                raise ValueError(f"NUL in {key}")
            value = ffi.new("char[]", value.encode("utf-8"))
            strings.append(value)
        elif key == "read_buffer_capacity":
            key = "ring_capacity"
        elif key in ("open_timeout", "connect_timeout", "write_stall_timeout", "inter_chunk_delay"):
            key += "_ms"
            value = _milliseconds(value)
        elif key in ("configuration_value", "alternate_setting"):
            setattr(opts, "has_" + key, 1)
        elif key == "detach_kernel_driver":
            value = 1 if value else -1
        setattr(opts, key, value)
    return wire_kind, opts, strings, flow_pins


def _open(endpoint: Endpoint, control: _OpenControl, interactive: bool) -> Channel:
    if isinstance(endpoint, CustomEndpoint):
        return open_custom(endpoint, control)
    wire_kind, opts, _pins, flow_pins = _native_endpoint(endpoint)
    channel_cls = BleChannel if isinstance(endpoint, BleEndpoint) else Channel
    return channel_cls(control.open(wire_kind, opts, interactive), flow_pins)


def supported_transports() -> frozenset[Transport]:
    """Return concrete transports available in the loaded native library."""
    query = getattr(native(), "allblue_supported_transports", None)
    mask = query() if query is not None else 0
    return frozenset(t for t in Transport if t != Transport.ALL and mask & (1 << t))


def supports_transport(transport: Transport) -> bool:
    transports = supported_transports()
    return bool(transports) if transport == Transport.ALL else transport in transports


class ALLBlue:
    supported_transports = staticmethod(supported_transports)
    supports_transport = staticmethod(supports_transport)
    ble = ble
    access_status = staticmethod(access_status)
    access_status_async = staticmethod(access_status_async)
    request_access = staticmethod(request_access)
    request_access_async = staticmethod(request_access_async)
    classic = classic
    is_discovering = staticmethod(is_discovering)
    watch_discovery_state = staticmethod(watch_discovery_state)

    @staticmethod
    @overload
    def open(endpoint: BleEndpoint, *, retry: OpenRetry | None = None, interactive: bool = False) -> BleChannel: ...

    @staticmethod
    @overload
    def open(endpoint: Endpoint, *, retry: OpenRetry | None = None, interactive: bool = False) -> Channel: ...

    @staticmethod
    def open(endpoint: Endpoint, *, retry: OpenRetry | None = None, interactive: bool = False) -> Channel:
        return _open(endpoint, _OpenControl(retry), interactive)

    @staticmethod
    @overload
    async def open_async(endpoint: BleEndpoint, *, retry: OpenRetry | None = None, interactive: bool = False) -> AsyncBleChannel: ...

    @staticmethod
    @overload
    async def open_async(endpoint: Endpoint, *, retry: OpenRetry | None = None, interactive: bool = False) -> AsyncChannel: ...

    @staticmethod
    async def open_async(endpoint: Endpoint, *, retry: OpenRetry | None = None, interactive: bool = False) -> AsyncChannel:
        control = _OpenControl(retry)
        try:
            return await open_cancellable(lambda: _open(endpoint, control, interactive))
        except asyncio.CancelledError:
            control.cancel()
            raise

    @staticmethod
    def devices(transport: Transport = Transport.ALL,
                filter: Callable[[ALLBlueDevice], bool] | None = None) -> list[ALLBlueDevice]:
        lib = native()
        out = ffi.new("allblue_device_t **")
        count = ffi.new("size_t *")
        check(lib.allblue_devices(transport, ffi.NULL, ffi.NULL, out, count))
        try:
            devices = [_device(out[0] + i) for i in range(count[0])]
        finally:
            lib.allblue_devices_free(out[0], count[0])
        return devices if filter is None else [dev for dev in devices if filter(dev)]

    @staticmethod
    def discover(transport: Transport = Transport.ALL,
                 filter: Callable[[ALLBlueDevice], bool] | None = None, *,
                 classic: ClassicDiscoveryOptions | None = None,
                 net: NetDiscoveryOptions | None = None,
                 interactive: bool = False) -> DeviceWatcher:
        if net is not None:
            if transport not in (Transport.NET, Transport.ALL) or classic is not None:
                raise ValueError("Network discovery options require the network transport")
            return discover_net(net, filter, interactive=interactive)
        box: _Inbox[ALLBlueDevice] = _Inbox()
        ctx = ffi.new_handle(box)
        callback = ffi.callback("allblue_discover_fn", _discovered)
        out = ffi.new("allblue_discoverer_t **")
        lib = native()
        if classic is not None:
            if interactive:
                raise InvalidArgError("Use transport=CLASSIC for interactive discovery")
            complete = ffi.callback("allblue_doorbell_fn", lambda _: box.complete())
            check(lib.allblue_discover_classic(classic.include_cached, complete, ffi.NULL, callback, ctx, out))
            return DeviceWatcher(box, lambda: lib.allblue_discover_stop(out[0]), (callback, complete, ctx), filter)
        if interactive:
            check(lib.allblue_discover_with_options(transport, True, ffi.NULL, callback, ctx, out))
        else:
            check(lib.allblue_discover(transport, ffi.NULL, callback, ctx, out))
        return DeviceWatcher(box, lambda: lib.allblue_discover_stop(out[0]), (callback, ctx), filter)


    @staticmethod
    async def discover_async(transport: Transport = Transport.ALL,
                             filter: Callable[[ALLBlueDevice], bool] | None = None, *,
                             classic: ClassicDiscoveryOptions | None = None,
                             net: NetDiscoveryOptions | None = None,
                             interactive: bool = False) -> DeviceWatcher:
        """Start discovery off the event loop, then consume the async watcher."""
        return await _start_cancellable(
            lambda: ALLBlue.discover(transport, filter, classic=classic, net=net, interactive=interactive),
            DeviceWatcher.close,
        )


open = ALLBlue.open
open_async = ALLBlue.open_async
devices = ALLBlue.devices
discover = ALLBlue.discover
discover_async = ALLBlue.discover_async
