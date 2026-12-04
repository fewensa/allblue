from __future__ import annotations

import asyncio
from collections import deque
from threading import Condition
from typing import Any, Callable, Generic, TypeVar
from weakref import finalize

from .endpoints import ALLBlueDevice
from .types import ConnectionState, Packet

T = TypeVar("T")
W = TypeVar("W", bound="_Subscription[Any]")


class _Inbox(Generic[T]):
    def __init__(self) -> None:
        self.condition = Condition()
        self.items: deque[T] = deque(maxlen=256)
        self.closed = False
        self.error: BaseException | None = None
        self.waiters: set[tuple[asyncio.AbstractEventLoop, asyncio.Event]] = set()

    def _wake(self) -> None:
        self.condition.notify_all()
        for loop, event in self.waiters:
            if not loop.is_closed():
                loop.call_soon_threadsafe(event.set)
        self.waiters.clear()

    def push(self, value: T) -> None:
        with self.condition:
            if not self.closed:
                self.items.append(value)
                self._wake()

    def complete(self, error: BaseException | None = None) -> None:
        with self.condition:
            if self.closed:
                return
            self.error = error
            self.closed = True
            self._wake()

    def finish(self) -> None:
        with self.condition:
            self.closed = True
            self.items.clear()
            self.error = None
            self._wake()


class _Subscription(Generic[T]):
    def __init__(self, inbox: _Inbox[T], stop: Callable[[], None], pins: tuple[Any, ...],
                 predicate: Callable[[T], bool] | None = None) -> None:
        self._inbox = inbox
        self._predicate = predicate
        self._release = finalize(self, self._stop, stop, pins)

    @staticmethod
    def _stop(stop: Callable[[], None], pins: tuple[Any, ...]) -> None:
        # The finalizer retains pins through the native callback drain.
        stop()

    def _complete(self) -> None:
        try:
            self._release()
        finally:
            self._inbox.complete()

    def close(self) -> None:
        try:
            self._release()
        finally:
            self._inbox.finish()

    def __enter__(self: W) -> W:
        return self

    def __exit__(self, *exc: object) -> None:
        self.close()

    async def __aenter__(self: W) -> W:
        return self

    async def __aexit__(self, *exc: object) -> None:
        await asyncio.to_thread(self.close)

    def __iter__(self: W) -> W:
        return self

    def __next__(self) -> T:
        box = self._inbox
        while True:
            with box.condition:
                box.condition.wait_for(lambda: box.closed or bool(box.items))
                if box.closed and not box.items:
                    if box.error is not None:
                        error, box.error = box.error, None
                        raise error
                    raise StopIteration
                value = box.items.popleft()
            if self._predicate is None or self._predicate(value):
                return value

    def __aiter__(self: W) -> W:
        return self

    async def __anext__(self) -> T:
        box = self._inbox
        loop = asyncio.get_running_loop()
        while True:
            with box.condition:
                if box.closed and not box.items:
                    if box.error is not None:
                        error, box.error = box.error, None
                        raise error
                    raise StopAsyncIteration
                if box.items:
                    value = box.items.popleft()
                    event = None
                else:
                    event = asyncio.Event()
                    box.waiters.add((loop, event))
            if event is not None:
                try:
                    await event.wait()
                finally:
                    with box.condition:
                        box.waiters.discard((loop, event))
            elif self._predicate is None or self._predicate(value):
                return value


class Watcher(_Subscription[bytes]):
    """Receive independent byte-stream chunks."""


class PacketWatcher(_Subscription[Packet]):
    """Receive one event per incoming packet."""


class StateWatcher(_Subscription[ConnectionState]):
    """Receive connection state changes."""


class DeviceWatcher(_Subscription[ALLBlueDevice]):
    """Receive discovered devices."""
