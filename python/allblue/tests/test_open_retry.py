import asyncio
import socket

import pytest

import allblue as ab


@pytest.mark.parametrize("attempts, delay, timeout", [
    (0, 0, 1), (-1, 0, 1), (2**32, 0, 1), (1, -0.0001, 1), (1, 0, 0),
    (1, 0, float("nan")), (1, float("inf"), 1), (1, 0, 2**32 / 1000),
])
def test_invalid_retry(attempts, delay, timeout):
    with pytest.raises(ab.InvalidArgError):
        ab.OpenRetry(attempts, delay, timeout)


def test_open_retries_the_same_tcp_target():
    async def run():
        with socket.socket() as server:
            server.setblocking(False)
            server.bind(("127.0.0.1", 0))
            ep = ab.TcpEndpoint(*server.getsockname())
            retry = ab.OpenRetry(max_attempts=30, delay=0.025, timeout=3)
            opening = asyncio.create_task(ab.open_async(ep, retry=retry))
            try:
                await asyncio.sleep(0.1)
                server.listen()
                async with await asyncio.wait_for(opening, 4) as channel:
                    loop = asyncio.get_running_loop()
                    peer, _ = await asyncio.wait_for(loop.sock_accept(server), 1)
                    with peer:
                        await channel.write(b"q")
                        assert await asyncio.wait_for(loop.sock_recv(peer, 1), 1) == b"q"
                        await loop.sock_sendall(peer, b"r")
                        assert await channel.read_exact(1, timeout=1) == b"r"
            finally:
                opening.cancel()

    asyncio.run(run())


def test_retry_delay_honors_timeout_and_cancellation():
    async def run():
        with socket.socket() as server:
            server.bind(("127.0.0.1", 0))
            ep = ab.TcpEndpoint(*server.getsockname())
            with pytest.raises(ab.TimeoutError):
                await asyncio.wait_for(ab.open_async(ep, retry=ab.OpenRetry(4, 3, 0.1)), 1)
            waiting = asyncio.create_task(ab.open_async(ep, retry=ab.OpenRetry(4, 3, 10)))
            await asyncio.sleep(0.05)
            waiting.cancel()
            with pytest.raises(asyncio.CancelledError):
                await asyncio.wait_for(waiting, 1)

    asyncio.run(run())
