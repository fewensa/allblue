import asyncio
import threading

import pytest

from allblue_hid import OpenRetry
from allblue_hid.open_retry import _open_async


def test_retry_validation():
    with pytest.raises(ValueError):
        OpenRetry(max_attempts=0, delay=0, timeout=1)
    with pytest.raises(ValueError):
        OpenRetry(max_attempts=1, delay=-1, timeout=1)
    with pytest.raises(ValueError):
        OpenRetry(max_attempts=1, delay=0, timeout=float("nan"))


def test_cancelled_async_open_disposes_late_result():
    async def run():
        loop = asyncio.get_running_loop()
        started = asyncio.Event()
        disposed = asyncio.Event()
        release = threading.Event()
        result = object()

        class Control:
            cancelled = False

            def cancel(self):
                self.cancelled = True

        control = Control()

        def open_device():
            loop.call_soon_threadsafe(started.set)
            assert release.wait(5)
            return result

        def dispose(device):
            assert device is result
            disposed.set()

        task = asyncio.create_task(_open_async(control, open_device, dispose))
        try:
            await asyncio.wait_for(started.wait(), 5)
            task.cancel()
            with pytest.raises(asyncio.CancelledError):
                await task
            assert control.cancelled
        finally:
            release.set()
        await asyncio.wait_for(disposed.wait(), 5)

    asyncio.run(run())
