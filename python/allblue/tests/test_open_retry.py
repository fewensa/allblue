import asyncio
import os
import sys
import socket
from threading import Timer

import pytest

import allblue as ab


@pytest.mark.parametrize("attempts, delay, timeout", [
    (0, 0, 1), (-1, 0, 1), (2**32, 0, 1), (1, -0.0001, 1), (1, 0, 0),
    (1, 0, float("nan")), (1, float("inf"), 1), (1, 0, 2**32 / 1000),
])
def test_invalid_retry(attempts, delay, timeout):
    with pytest.raises(ab.InvalidArgError):
        ab.OpenRetry(attempts, delay, timeout)


def test_open_retries_the_same_tcp_target(monkeypatch):
    from allblue import open_retry

    native = open_retry.native()
    calls = []

    class Access:
        def __getattr__(self, name):
            return getattr(native, name)

        def allblue_open_with_options(self, endpoint, options, out):
            calls.append((endpoint.kind, bool(options.interactive)))
            return native.allblue_open_with_options(endpoint, options, out)

    monkeypatch.setattr(open_retry, "native", Access)

    async def run():
        with socket.socket() as server:
            server.setblocking(False)
            server.bind(("127.0.0.1", 0))
            ep = ab.TcpEndpoint(*server.getsockname())
            retry = ab.OpenRetry(max_attempts=30, delay=0.025, timeout=3)
            opening = asyncio.create_task(ab.open_async(ep, retry=retry, interactive=True))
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
    assert calls == [(5, True)]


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


def test_sync_retry_reopens_a_refused_target():
    with socket.socket() as server:
        server.settimeout(3)
        server.bind(("127.0.0.1", 0))
        opener = Timer(0.1, server.listen)
        opener.start()
        try:
            ep = ab.TcpEndpoint(*server.getsockname())
            with ab.open(ep, retry=ab.OpenRetry(40, 0.025, 3)) as channel:
                peer, _ = server.accept()
                with peer:
                    channel.write(b"q")
                    assert peer.recv(1) == b"q"
                    peer.sendall(b"r")
                    assert channel.read_exact(1, timeout=1) == b"r"
        finally:
            opener.cancel()
            opener.join()

@pytest.mark.skipif(sys.platform != "linux", reason="Uses the Linux serial path permission check")
@pytest.mark.parametrize("interactive", [False, True])
def test_denied_serial_access_ends_the_open(tmp_path, interactive):
    target = tmp_path / "denied"
    target.touch(mode=0)
    if os.access(target, os.R_OK | os.W_OK):
        pytest.skip("This identity can bypass the file's permission bits")
    with pytest.raises(ab.PermissionError, match="Access denied"):
        ab.open(ab.SerialEndpoint(path=str(target)), interactive=interactive,
                retry=ab.OpenRetry(4, 1, 0.1))
