import asyncio
import socket
import time

import allblue
from allblue.access import _evaluate
from allblue.open_retry import OpenRetry, _OpenControl


def test_access_exact_endpoint_and_noninteractive_open():
    with socket.socket() as peer:
        peer.settimeout(2)
        peer.bind(("127.0.0.1", 0))
        peer.listen()
        endpoint = allblue.TcpEndpoint(host="127.0.0.1", port=peer.getsockname()[1], read_buffer_capacity=64)
        request = allblue.AccessRequest.open(endpoint)
        assert allblue.access_status(request) == allblue.AccessResult(allblue.AccessStatus.READY, endpoint)
        prepared = allblue.request_access(request, timeout=1)
        assert prepared == allblue.AccessResult(allblue.AccessStatus.READY, endpoint)
        with allblue.open(prepared.endpoint, interactive=False) as channel:
            conn, _ = peer.accept()
            with conn:
                channel.write(b"A")
                assert conn.recv(1) == b"A"
        assert allblue.request_access(allblue.AccessRequest.select(endpoint)) == allblue.AccessResult(
            allblue.AccessStatus.UNSUPPORTED
        )


def test_access_async_and_native_control():
    request = allblue.AccessRequest.open(allblue.TcpEndpoint(host="127.0.0.1", port=9))

    async def query():
        passive = await allblue.access_status_async(request)
        prepared = await allblue.request_access_async(request, timeout=1)
        assert passive == prepared == allblue.AccessResult(allblue.AccessStatus.READY, request.endpoint)

    asyncio.run(query())
    cancelled = _OpenControl(None)
    cancelled.cancel()
    assert _evaluate(request, True, cancelled) == allblue.AccessResult(allblue.AccessStatus.CANCELLED)
    expired = _OpenControl(OpenRetry(1, 0, 0.001))
    time.sleep(0.01)
    assert _evaluate(request, True, expired) == allblue.AccessResult(allblue.AccessStatus.TIMEOUT)


def test_access_owns_prepared_fd():
    import os
    import sys

    import pytest

    if not sys.platform.startswith("linux"):
        pytest.skip("This vector supplies the Linux native descriptor path")
    with open(os.devnull, "rb") as source:
        original = source.fileno()
        endpoint = allblue.UsbEndpoint(vid=0x1209, pid=1, device_id="captured-attachment", android_fd=original)
        result = allblue.request_access(allblue.AccessRequest.open(endpoint))
    try:
        assert result.status == allblue.AccessStatus.READY
        assert result.endpoint.device_id == endpoint.device_id
        fd = result.endpoint.android_fd
        assert fd != original and not os.get_inheritable(fd)
        os.fstat(fd)
    finally:
        result.close()
    with pytest.raises(OSError):
        os.fstat(fd)


def test_local_network_access_outside_an_app_host():
    request = allblue.AccessRequest.local_network()
    assert allblue.access_status(request) == allblue.AccessResult(allblue.AccessStatus.UNSUPPORTED)
    assert asyncio.run(allblue.request_access_async(request)) == allblue.AccessResult(allblue.AccessStatus.UNSUPPORTED)


def test_supported_transports_for_a_previous_binary(monkeypatch):
    from allblue import client

    monkeypatch.setattr(client, "native", object)
    assert allblue.supported_transports() == frozenset()
    assert not allblue.supports_transport(allblue.Transport.ALL)


def test_supported_transports_follows_the_loaded_mask(monkeypatch):
    from allblue import client

    class WirelessBinary:
        def allblue_supported_transports(self):
            return 0b100110

    monkeypatch.setattr(client, "native", WirelessBinary)
    assert allblue.supported_transports() == {allblue.Transport.BLE, allblue.Transport.CLASSIC, allblue.Transport.NET}
    assert allblue.supports_transport(allblue.Transport.ALL)
    assert not allblue.supports_transport(allblue.Transport.USB)
