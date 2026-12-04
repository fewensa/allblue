from __future__ import annotations

import asyncio
from dataclasses import fields
from typing import Any, Callable

from ._cdefs import ffi
from ._loader import native
from .channel import AsyncChannel, Channel, open_cancellable, _flow, _milliseconds
from .discovery_state import is_discovering, watch_discovery_state
from .endpoints import (ALLBlueDevice, BleDetail, BleEndpoint, ClassicDetail, ClassicEndpoint,
                        DeviceDetail, Endpoint, SerialDetail, SerialEndpoint, UsbDetail, UsbEndpoint)
from .errors import check
from .net import _open_tcp, _open_udp
from .open_retry import OpenRetry, _OpenControl
from .net_types import TcpEndpoint, UdpEndpoint
from .types import ClassicDiscoveryOptions, Transport
from .watcher import DeviceWatcher, _Inbox


def _text(value: Any) -> str:
    return bytes(ffi.string(value)).decode("utf-8")


def _device(item: Any) -> ALLBlueDevice:
    transport = Transport(item.transport)
    uuids = tuple(_text(item.service_uuids[i]) for i in range(item.service_uuids_len))
    serial = _text(item.serial_number) if item.serial_number else None
    detail: DeviceDetail
    if transport == Transport.BLE:
        data = bytes(ffi.buffer(item.manufacturer_data, item.manufacturer_data_len))
        detail = BleDetail(item.rssi, bool(item.connectable), item.manufacturer_company_id, data, uuids)
    elif transport == Transport.CLASSIC:
        detail = ClassicDetail(bool(item.paired), item.rssi, uuids)
    elif transport == Transport.USB:
        detail = UsbDetail(item.vid, item.pid, item.interface_number, serial)
    else:
        detail = SerialDetail(_text(item.path), item.vid, item.pid, serial)
    return ALLBlueDevice(_text(item.id), _text(item.name) if item.name else None, transport, detail)


def _discovered(item: Any, ctx: Any) -> None:
    ffi.from_handle(ctx).push(_device(item))


def _open(endpoint: Endpoint, control: _OpenControl, interactive: bool) -> Channel:
    if isinstance(endpoint, TcpEndpoint):
        return _open_tcp(endpoint, control, interactive)
    if isinstance(endpoint, UdpEndpoint):
        return _open_udp(endpoint, control, interactive)
    transports = {BleEndpoint: ("ble", 1), ClassicEndpoint: ("classic", 2),
                  UsbEndpoint: ("usb", 3), SerialEndpoint: ("serial", 4)}
    kind, wire_kind = transports[type(endpoint)]
    opts = ffi.new(f"allblue_{kind}_open_opts_t *")
    opts.struct_size = ffi.sizeof(opts[0])
    strings = []
    flow_pins: tuple[Any, ...] = ()
    for field in fields(endpoint):
        key = field.name
        value = getattr(endpoint, key)
        if value is None:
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
        elif key.endswith("_timeout"):
            key += "_ms"
            value = _milliseconds(value)
        elif key in ("configuration_value", "alternate_setting"):
            setattr(opts, "has_" + key, 1)
        elif key == "detach_kernel_driver":
            value = 1 if value else -1
        setattr(opts, key, value)
    return Channel(control.open(wire_kind, opts, interactive), flow_pins)


class ALLBlue:
    is_discovering = staticmethod(is_discovering)
    watch_discovery_state = staticmethod(watch_discovery_state)

    @staticmethod
    def open(endpoint: Endpoint, *, retry: OpenRetry | None = None, interactive: bool = False) -> Channel:
        return _open(endpoint, _OpenControl(retry), interactive)

    @staticmethod
    async def open_async(endpoint: Endpoint, *, retry: OpenRetry | None = None,
                         interactive: bool = False) -> AsyncChannel:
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
            devices = [_device(out[0][i]) for i in range(count[0])]
        finally:
            lib.allblue_devices_free(out[0], count[0])
        return devices if filter is None else [dev for dev in devices if filter(dev)]

    @staticmethod
    def discover(transport: Transport = Transport.ALL,
                 filter: Callable[[ALLBlueDevice], bool] | None = None, *,
                 classic: ClassicDiscoveryOptions | None = None) -> DeviceWatcher:
        box: _Inbox[ALLBlueDevice] = _Inbox()
        ctx = ffi.new_handle(box)
        callback = ffi.callback("allblue_discover_fn", _discovered)
        out = ffi.new("allblue_discoverer_t **")
        lib = native()
        if classic is not None:
            complete = ffi.callback("allblue_doorbell_fn", lambda _: box.complete())
            check(lib.allblue_discover_classic(classic.include_cached, complete, ffi.NULL, callback, ctx, out))
            return DeviceWatcher(box, lambda: lib.allblue_discover_stop(out[0]), (callback, complete, ctx), filter)
        check(lib.allblue_discover(transport, ffi.NULL, callback, ctx, out))
        return DeviceWatcher(box, lambda: lib.allblue_discover_stop(out[0]), (callback, ctx), filter)


open = ALLBlue.open
open_async = ALLBlue.open_async
devices = ALLBlue.devices
discover = ALLBlue.discover
