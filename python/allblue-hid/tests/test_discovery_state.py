import asyncio

import pytest

from allblue_hid import ALLBlueHidDevice as Hid


def test_overlapping_arrival_monitors():
    with Hid.watch_discovery_state() as states:
        assert next(states) is False
        Hid.devices()
        assert not Hid.is_discovering()
        with Hid.discover() as first, Hid.discover():
            assert next(states) is True
            first.close()
            assert Hid.is_discovering()
            with Hid.watch_discovery_state() as late:
                assert next(late) is True
        assert next(states) is False
    assert list(states) == []


def test_cancel_pending_async_state():
    async def run():
        async with Hid.watch_discovery_state() as states:
            assert await anext(states) is False
            reader = asyncio.create_task(anext(states))
            await asyncio.sleep(0)
            reader.cancel()
            with pytest.raises(asyncio.CancelledError):
                await reader
            assert [value async for value in states] == []

    asyncio.run(asyncio.wait_for(run(), 3))
