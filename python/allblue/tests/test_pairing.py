import asyncio
import os
from threading import Event

import pytest

import allblue

pytestmark = pytest.mark.skipif(os.getenv("ALLBLUE_PAIRING_FIXTURE") != "1", reason="requires the Classic pairing ABI fixture")

CONFIRM = "00:11:22:33:44:55"
PIN = "00:11:22:33:44:66"
DISPLAY = "00:11:22:33:44:67"
READY = "00:11:22:33:44:68"
UNSUPPORTED = "00:11:22:33:44:69"


def pair(target, handler):
    return allblue.AccessRequest.pair(allblue.ClassicEndpoint(device_id=target), handler=handler)


def assert_prompt(prompt, target, kind):
    assert prompt.device_id == target
    assert prompt.kind == kind
    assert prompt.passkey == (321456 if kind == allblue.PairingKind.CONFIRM else None)
    if kind == allblue.PairingKind.DISPLAY_PIN:
        assert prompt.display_pin == "0042"


@pytest.mark.parametrize("target,kind,reply,state", [
    (CONFIRM, allblue.PairingKind.CONFIRM, allblue.PairingReply.accept(), allblue.AccessStatus.READY),
    (PIN, allblue.PairingKind.REQUEST_PIN, allblue.PairingReply.pin("1234"), allblue.AccessStatus.READY),
    (DISPLAY, allblue.PairingKind.DISPLAY_PIN, allblue.PairingReply.accept(), allblue.AccessStatus.READY),
    (READY, None, allblue.PairingReply.reject(), allblue.AccessStatus.READY),
    (UNSUPPORTED, None, allblue.PairingReply.reject(), allblue.AccessStatus.UNSUPPORTED),
    (CONFIRM, allblue.PairingKind.CONFIRM, allblue.PairingReply.reject(), allblue.AccessStatus.DENIED),
    (CONFIRM, allblue.PairingKind.CONFIRM, allblue.PairingReply.cancel(), allblue.AccessStatus.CANCELLED),
])
def test_pairing_challenge(target, kind, reply, state):
    def handle(prompt):
        assert_prompt(prompt, target, kind)
        return reply

    request = pair(target, handle)
    assert allblue.access_status(request).status == allblue.AccessStatus.PAIRING_NEEDED
    result = allblue.request_access(request, timeout=1)
    assert result.status == state
    assert (result.endpoint.device_id if result.endpoint else None) == (target if state == allblue.AccessStatus.READY else None)
    if target == CONFIRM and state == allblue.AccessStatus.READY and os.getenv("ALLBLUE_PAIRING_PEER_CASES") == "1":
        with allblue.open(result.endpoint, interactive=False) as channel:
            channel.write(b"C")
            assert channel.read_exact(1) == b"C"


def test_pairing_sync_timeout_ignores_late_reply():
    prompted, release = Event(), Event()

    def handle(prompt):
        assert_prompt(prompt, CONFIRM, allblue.PairingKind.CONFIRM)
        prompted.set()
        release.wait(2)
        return allblue.PairingReply.accept()

    try:
        result = allblue.request_access(pair(CONFIRM, handle), timeout=0.25)
        assert prompted.is_set()
        assert result == allblue.AccessResult(allblue.AccessStatus.TIMEOUT)
    finally:
        release.set()


def test_pairing_async_operates_on_caller_loop():
    async def run():
        loop = asyncio.get_running_loop()

        async def supply(prompt):
            assert asyncio.get_running_loop() == loop
            assert_prompt(prompt, PIN, allblue.PairingKind.REQUEST_PIN)
            return allblue.PairingReply.pin("1234")

        request = pair(PIN, supply)
        assert (await allblue.access_status_async(request)).status == allblue.AccessStatus.PAIRING_NEEDED
        result = await allblue.request_access_async(request, timeout=2)
        assert result.status == allblue.AccessStatus.READY
        assert result.endpoint.device_id == PIN
        if os.getenv("ALLBLUE_PAIRING_PEER_CASES") == "1":
            async with await allblue.open_async(result.endpoint, interactive=False) as channel:
                await channel.write(b"C")
                assert await channel.read_exact(1) == b"C"

        seen, stopped = asyncio.Event(), asyncio.Event()

        async def blocked(_):
            seen.set()
            try:
                await asyncio.Future()
            finally:
                stopped.set()

        task = asyncio.create_task(allblue.request_access_async(pair(CONFIRM, blocked), timeout=3))
        await asyncio.wait_for(seen.wait(), 2)
        task.cancel()
        with pytest.raises(allblue.ALLBlueCancelledError):
            await task
        await asyncio.wait_for(stopped.wait(), 2)

    asyncio.run(run())
