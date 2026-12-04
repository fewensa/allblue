from __future__ import annotations

import asyncio
import math
from threading import RLock
from typing import Any, Callable, Coroutine, TypeVar
from weakref import WeakSet

from ._cdefs import ffi
from ._loader import native
from .channel_lifecycle import DisconnectKind, DisconnectReason, WriteReport, execute, prepare, terminal_reason
from .net_types import NetInfo
from .errors import DisconnectedError, TimeoutError, cancellable, check
from .types import Buffer, ConnectionState, CustomFlowConfig, Packet, PacketKind, WriteMode
from .watcher import PacketWatcher, StateWatcher, Watcher, _Inbox, _Subscription

S = TypeVar("S", Watcher, PacketWatcher, StateWatcher)


def _milliseconds(seconds: float) -> int:
    if seconds < 0:
        raise ValueError("Negative timeout")
    return math.ceil(seconds * 1000)


def _parse(data: Any, length: int, credits: Any, mtu: Any, context: Any) -> None:
    config: CustomFlowConfig = ffi.from_handle(context)
    decision = config.parse_packet(ffi.buffer(data, length)[:])
    credits[0] = decision.credit_delta
    mtu[0] = decision.new_mtu or 0


def _flow(config: CustomFlowConfig) -> tuple[Any, ...]:
    context = ffi.new_handle(config)
    callback = ffi.callback("allblue_flow_parse_fn", _parse)
    flow = ffi.new("allblue_custom_flow_t *")
    flow.struct_size = ffi.sizeof(flow[0])
    flow.initial_credits = config.initial_credits
    flow.initial_mtu = config.initial_mtu
    flow.parse_fn = callback
    flow.user_data = context
    return flow, context, callback


def _data(data: Any, length: int, context: Any) -> None:
    ffi.from_handle(context).push(ffi.buffer(data, length)[:])


def _packet(p: Any, context: Any) -> None:
    def text(ptr: Any) -> str | None:
        return bytes(ffi.string(ptr)).decode() if ptr else None
    ffi.from_handle(context).push(Packet(
        bytes(ffi.buffer(p.data, p.length)), text(p.service_uuid), text(p.characteristic_uuid),
        PacketKind(p.kind), text(p.remote_ip), p.remote_port if p.remote_ip else None, text(p.source),
    ))


def _state(state: int, context: Any) -> None:
    inbox = ffi.from_handle(context)
    inbox.push(ConnectionState(state))
    if state == ConnectionState.DISCONNECTED:
        inbox.complete()


class Channel:
    def __init__(self, pointer: Any, flow_pins: tuple[Any, ...] = ()) -> None:
        self._lib = native()
        self._lock = RLock()
        self._watches: WeakSet[_Subscription[Any]] = WeakSet()
        # The managed pointer also lives on each active call's stack. Close
        # can wake a blocking read without freeing its handle underneath it.
        pins = {"flow": flow_pins}
        free = self._lib.allblue_channel_free

        def release(ptr: Any) -> None:
            free(ptr)
            pins.clear()

        self._terminal: DisconnectReason | None = None
        self._pins = pins
        self._ptr = ffi.gc(pointer, release)

    def _live(self) -> Any:
        ptr = self._ptr
        if ptr is None:
            raise DisconnectedError("Channel closed")
        return ptr

    @property
    def state(self) -> ConnectionState:
        ptr = self._ptr
        if ptr is None:
            return ConnectionState.DISCONNECTED
        return ConnectionState(self._lib.allblue_channel_state(ptr))

    @property
    def disconnect_reason(self) -> DisconnectReason | None:
        ptr = self._ptr
        if ptr is None:
            return self._terminal
        if not hasattr(self._lib, "allblue_channel_disconnect_reason"):
            if self.state == ConnectionState.DISCONNECTED:
                return DisconnectReason(DisconnectKind.UNKNOWN)
            return None
        return terminal_reason(self._lib, ptr)

    def write_report(self, data: Buffer, mode: WriteMode = WriteMode.DEFAULT, *,
                     on_submitted: Callable[[], None] | None = None,
                     characteristic_uuid: str | None = None, with_response: bool | None = None) -> WriteReport:
        ticket = prepare(self._lib, self._live())
        return execute(self._lib, ticket, data, mode, on_submitted,
                       characteristic_uuid=characteristic_uuid, with_response=with_response)

    def cancel_writes(self) -> None:
        check(self._lib.allblue_channel_cancel_writes(self._live()))

    @property
    def max_packet_size(self) -> int:
        return int(self._lib.allblue_channel_max_packet_size(self._live()))

    def net_info(self) -> NetInfo | None:
        """Read the connected TCP endpoints while the channel handle is live."""
        info = ffi.new("allblue_net_info_t *")
        status = self._lib.allblue_channel_net_info(self._live(), info)
        if status == self._lib.ALLBLUE_ERR_UNSUPPORTED:
            return None
        check(status)
        return NetInfo(bytes(ffi.string(info.local_ip)).decode() or None, info.local_port or None,
                       bytes(ffi.string(info.remote_ip)).decode() or None, info.remote_port or None,
                       info.local_scope_id, info.remote_scope_id)

    def write(self, data: Buffer, mode: WriteMode = WriteMode.DEFAULT, *,
              characteristic_uuid: str | None = None, with_response: bool | None = None) -> None:
        view = ffi.from_buffer("const uint8_t[]", data)
        if characteristic_uuid is not None or with_response is not None:
            if characteristic_uuid and "\0" in characteristic_uuid:
                raise ValueError("Embedded NUL in characteristic UUID")
            check(self._lib.allblue_ble_write_characteristic(self._live(),
                  ffi.NULL if characteristic_uuid is None else characteristic_uuid.encode(),
                  -1 if with_response is None else int(with_response), mode, view, len(view)))
            return
        check(self._lib.allblue_channel_write(self._live(), view, len(view), mode))

    def read(self, max_bytes: int, timeout: float | None = 2.0) -> bytes:
        dest = ffi.new("uint8_t[]", max_bytes)
        count = ffi.new("size_t *")
        ms = 0xffffffff if timeout is None else _milliseconds(timeout)
        while True:
            status = self._lib.allblue_channel_read(self._live(), dest, max_bytes, ms, count)
            if status != -4 or timeout is not None:
                check(status)
                return bytes(ffi.buffer(dest, count[0]))

    def read_exact(self, length: int, timeout: float = 2.0) -> bytes:
        dest = ffi.new("uint8_t[]", length)
        check(self._lib.allblue_channel_read_exact(self._live(), dest, length, _milliseconds(timeout)))
        return bytes(ffi.buffer(dest, length))

    def try_read(self, max_bytes: int = 4096) -> bytes:
        dest = ffi.new("uint8_t[]", max_bytes)
        count = ffi.new("size_t *")
        check(self._lib.allblue_channel_try_read(self._live(), dest, max_bytes, count))
        return bytes(ffi.buffer(dest, count[0]))

    def clear_read_buffer(self) -> None:
        check(self._lib.allblue_channel_clear_read_buffer(self._live()))

    def _watch(self, cls: type[S], register: Any, callback: Any) -> S:
        box: _Inbox[Any] = _Inbox()
        context = ffi.new_handle(box)
        watch_id = ffi.new("uint64_t *")
        with self._lock:
            ptr = self._live()
            check(register(ptr, callback, context, watch_id))
            lib = self._lib
            lock = self._lock

            def stop() -> None:
                with lock:
                    status = lib.allblue_channel_unwatch(ptr, watch_id[0])
                    # Disconnect may already have drained this subscription.
                    if status != -2:
                        check(status)

            watcher = cls(box, stop, (context, callback))
            self._watches.add(watcher)
            return watcher

    def watch(self) -> Watcher:
        return self._watch(Watcher, self._lib.allblue_channel_watch,
                           ffi.callback("allblue_watch_data_fn", _data))

    def watch_packets(self) -> PacketWatcher:
        return self._watch(PacketWatcher, self._lib.allblue_channel_watch_packet_details,
                           ffi.callback("allblue_packet_detail_fn", _packet))

    def watch_state(self) -> StateWatcher:
        return self._watch(StateWatcher, self._lib.allblue_channel_watch_state,
                           ffi.callback("allblue_watch_state_fn", _state))

    def set_custom_flow(self, flow: CustomFlowConfig | None) -> None:
        pins = () if flow is None else _flow(flow)
        with self._lock:
            check(self._lib.allblue_channel_set_custom_flow(self._live(), pins[0] if pins else ffi.NULL))
            self._pins["flow"] = pins

    def close(self) -> None:
        with self._lock:
            if self._ptr is None:
                return
            check(self._lib.allblue_channel_close(self._ptr))
            self._terminal = self.disconnect_reason
            for watcher in list(self._watches):
                if isinstance(watcher, StateWatcher):
                    watcher._complete()
                else:
                    watcher.close()
            self._ptr = None

    def _as_async(self) -> AsyncChannel:
        return AsyncChannel(self)

    def __enter__(self) -> Channel:
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()


async def open_cancellable(operation: Callable[[], Channel]) -> AsyncChannel:
    task = asyncio.create_task(asyncio.to_thread(operation))
    try:
        return (await cancellable(asyncio.shield(task)))._as_async()
    except asyncio.CancelledError:
        def discard(done: asyncio.Task[Channel]) -> None:
            if not done.cancelled() and done.exception() is None:
                done.result().close()
        task.add_done_callback(discard)
        raise


class AsyncChannel:
    def __init__(self, channel: Channel) -> None:
        self._channel = channel

    @property
    def state(self) -> ConnectionState:
        return self._channel.state

    @property
    def disconnect_reason(self) -> DisconnectReason | None:
        return self._channel.disconnect_reason

    def write_report(self, data: Buffer, mode: WriteMode = WriteMode.DEFAULT, *,
                     on_submitted: Callable[[], None] | None = None,
                     characteristic_uuid: str | None = None, with_response: bool | None = None) -> Coroutine[Any, Any, WriteReport]:
        lib = self._channel._lib
        ticket = prepare(lib, self._channel._live())
        payload = bytes(data)
        async def run() -> WriteReport:
            return await cancellable(asyncio.to_thread(execute, lib, ticket, payload, mode, on_submitted,
                                                       characteristic_uuid=characteristic_uuid, with_response=with_response))
        return run()

    async def cancel_writes(self) -> None:
        self._channel.cancel_writes()

    @property
    def max_packet_size(self) -> int:
        return self._channel.max_packet_size

    def net_info(self) -> NetInfo | None:
        return self._channel.net_info()

    def write(self, data: Buffer, mode: WriteMode = WriteMode.DEFAULT, *,
              characteristic_uuid: str | None = None, with_response: bool | None = None) -> Coroutine[Any, Any, None]:
        lib = self._channel._lib
        if not hasattr(lib, "allblue_channel_prepare_write"):
            return cancellable(asyncio.to_thread(self._channel.write, data, mode,
                               characteristic_uuid=characteristic_uuid, with_response=with_response))
        ticket = prepare(lib, self._channel._live())
        payload = bytes(data)
        async def run() -> None:
            await cancellable(asyncio.to_thread(execute, lib, ticket, payload, mode, None, raise_status=True,
                                                 characteristic_uuid=characteristic_uuid, with_response=with_response))
        return run()

    async def read(self, max_bytes: int, timeout: float | None = 2.0) -> bytes:
        return await self._read(max_bytes, timeout, exact=False)

    async def read_exact(self, length: int, timeout: float = 2.0) -> bytes:
        return await self._read(length, timeout, exact=True)

    async def _read(self, length: int, timeout: float | None, *, exact: bool) -> bytes:
        loop = asyncio.get_running_loop()
        deadline = None if timeout is None else loop.time() + _milliseconds(timeout) / 1000
        received = bytearray()
        while True:
            # Only the awaiting task consumes the pull ring. The native broadcast
            # callback fires before ring insertion, so it cannot signal readability.
            chunk = self._channel.try_read(length - len(received))
            if not exact and (chunk or length == 0):
                return chunk
            received.extend(chunk)
            if len(received) == length:
                return bytes(received)
            wait = 0.0 if chunk else 0.01
            if deadline is not None:
                remaining = deadline - loop.time()
                if remaining <= 0:
                    raise TimeoutError("Read timed out")
                wait = min(wait, remaining)
            await cancellable(asyncio.sleep(wait))

    def try_read(self, max_bytes: int = 4096) -> bytes:
        return self._channel.try_read(max_bytes)

    def clear_read_buffer(self) -> None:
        self._channel.clear_read_buffer()

    def watch(self) -> Watcher:
        return self._channel.watch()

    def watch_packets(self) -> PacketWatcher:
        return self._channel.watch_packets()

    def watch_state(self) -> StateWatcher:
        return self._channel.watch_state()

    def set_custom_flow(self, flow: CustomFlowConfig | None) -> None:
        self._channel.set_custom_flow(flow)

    async def close(self) -> None:
        await asyncio.to_thread(self._channel.close)

    async def __aenter__(self) -> AsyncChannel:
        return self

    async def __aexit__(self, *exc: object) -> None:
        await self.close()
