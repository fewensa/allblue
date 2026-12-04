"""One-operation Classic pairing challenges."""
from __future__ import annotations

import asyncio
from concurrent.futures import Future, TimeoutError as Pending
from dataclasses import dataclass
from enum import IntEnum
from threading import Event, Thread
from typing import Any, Awaitable, Callable, TypeVar

from ._cdefs import ffi
from ._loader import native
from .errors import ALLBlueCancelledError, InvalidArgError, NotFoundError, TimeoutError, check


class PairingKind(IntEnum):
    REQUEST_PIN = 1
    CONFIRM = 2
    DISPLAY_PIN = 3


@dataclass(frozen=True)
class PairingPrompt:
    kind: PairingKind
    device_id: str
    passkey: int | None = None
    display_pin: str | None = None


@dataclass(frozen=True)
class PairingReply:
    _decision: int
    _pin: str | None = None

    @classmethod
    def reject(cls) -> PairingReply:
        return cls(0)

    @classmethod
    def accept(cls) -> PairingReply:
        return cls(1)

    @classmethod
    def pin(cls, value: str) -> PairingReply:
        return cls(2, value)

    @classmethod
    def cancel(cls) -> PairingReply:
        return cls(-11)


PairingHandler = Callable[[PairingPrompt], "PairingReply | Awaitable[PairingReply]"]
T = TypeVar("T")
_ENDED = (ALLBlueCancelledError, TimeoutError, NotFoundError)
_POLL = 0.01


def _background(operation: Callable[[], T]) -> Future[T]:
    result: Future[T] = Future()

    def run() -> None:
        try:
            result.set_result(operation())
        except BaseException as error:
            result.set_exception(error)

    Thread(target=run, daemon=True).start()
    return result


async def _await_reply(reply: Awaitable[PairingReply]) -> PairingReply:
    return await reply


def _handle(handler: PairingHandler, prompt: PairingPrompt, stop: Event,
            loop: asyncio.AbstractEventLoop | None) -> PairingReply:
    reply = handler(prompt)
    if isinstance(reply, Awaitable):
        if loop is None:
            if asyncio.iscoroutine(reply):
                reply.close()
            raise InvalidArgError("An async pairing handler requires request_access_async")
        pending = asyncio.run_coroutine_threadsafe(_await_reply(reply), loop)
        while not stop.is_set():
            try:
                reply = pending.result(_POLL)
                break
            except Pending:
                if pending.done():
                    return pending.result()
        else:
            pending.cancel()
            return PairingReply.cancel()
    if not isinstance(reply, PairingReply):
        raise InvalidArgError("Expected a PairingReply")
    return reply


class _PairingDialog:
    def __init__(self, milliseconds: int) -> None:
        self.lib = native()
        out = ffi.new("allblue_pairing_dialog_t **")
        check(self.lib.allblue_pairing_dialog_new(milliseconds, out))
        self.handle = ffi.gc(out[0], self.lib.allblue_pairing_dialog_free)

    def cancel(self) -> None:
        self.lib.allblue_pairing_dialog_cancel(self.handle)

    def run(self, operation: Callable[[], T], handler: PairingHandler,
            loop: asyncio.AbstractEventLoop | None = None) -> T:
        finished = Event()
        worker = _background(operation)
        pending: tuple[int, PairingKind, Future[PairingReply]] | None = None
        try:
            while not worker.done():
                if pending is None:
                    try:
                        ticket, prompt = self._take()
                    except _ENDED:
                        break
                    if prompt is not None:
                        reply = _background(lambda prompt=prompt: _handle(handler, prompt, finished, loop))
                        pending = ticket, prompt.kind, reply
                elif pending[2].done():
                    ticket, kind, reply = pending
                    response = reply.result()
                    try:
                        self._reply(ticket, response, kind)
                    except _ENDED:
                        break
                    pending = None
                try:
                    return worker.result(_POLL)
                except Pending:
                    if worker.done():
                        return worker.result()
            return worker.result()
        finally:
            finished.set()
            if not worker.done():
                self.cancel()
                # Only a returned worker releases the native request and dialog borrow.
                try:
                    worker.result()
                except BaseException:
                    pass

    def _take(self) -> tuple[int, PairingPrompt | None]:
        out = ffi.new("allblue_pairing_prompt_t **")
        check(self.lib.allblue_pairing_dialog_take(self.handle, out))
        if not out[0]:
            return 0, None
        try:
            raw = out[0]
            device = ffi.string(raw.device_id).decode("utf-8") if raw.device_id else ""
            display = ffi.string(raw.display_pin).decode("utf-8") if raw.display_pin else None
            try:
                kind = PairingKind(raw.kind)
            except ValueError as exc:
                raise InvalidArgError("Unknown Classic pairing challenge") from exc
            if not device or (kind == PairingKind.DISPLAY_PIN and not display):
                raise InvalidArgError("Incomplete Classic pairing challenge")
            passkey = raw.passkey_or_minus_one
            return raw.ticket, PairingPrompt(kind, device, passkey if passkey >= 0 else None, display)
        finally:
            self.lib.allblue_pairing_prompt_free(out[0])

    def _reply(self, ticket: int, reply: PairingReply, kind: PairingKind) -> None:
        pin: Any = ffi.NULL
        if reply._decision == 2:
            text = (reply._pin or "").encode("utf-8")
            if kind != PairingKind.REQUEST_PIN or not 1 <= len(text) <= 255 or b"\0" in text:
                raise InvalidArgError("Expected a pairing PIN of 1–255 UTF-8 bytes")
            pin = ffi.new("char[]", text)
        elif reply._decision not in (0, -11) and (reply._decision != 1 or kind == PairingKind.REQUEST_PIN):
            raise InvalidArgError("Reply does not match the Classic pairing challenge")
        check(self.lib.allblue_pairing_dialog_reply(self.handle, ticket, reply._decision, pin))
