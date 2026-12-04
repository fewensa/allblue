import asyncio
import socket
import sys
from contextlib import ExitStack
from threading import Timer

import pytest

import allblue as ab
from allblue import net


def peers(stack):
    result = []
    for _ in range(3):
        sock = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
        sock.bind(("127.0.0.1", 0))
        sock.settimeout(2)
        result.append(sock)
    return result


def options(links, sockets):
    link = next(row for row in links if row.bind.local_ip == "127.0.0.1")
    assert link.kind == ab.InterfaceKind.LOOPBACK and link.bind.interface_index and link.prefix_len <= 32
    probes = tuple(ab.UdpProbeSpec(
        sock.getsockname()[1], b"query", ab.UdpProbeTarget.HOST_SWEEP, "127.0.0.1/32",
        interval=0.1, start_after=delay, max_hosts=1,
    ) for sock, delay in zip(sockets, (0, 0.1, 0.8)))
    return ab.NetDiscoveryOptions(bind=link.bind, udp_probes=probes, stop_udp_on_first_match=True)


def answer(sock, payload):
    query, source = sock.recvfrom(100)
    assert query == b"query"
    sock.sendto(payload, source)


def valid(device):
    return device.detail.raw_probe_response == b"valid"


def check_cancelled(sock):
    sock.settimeout(0.9)
    with pytest.raises(socket.timeout):
        sock.recvfrom(100)


def test_interface_bound_fallbacks():
    with ExitStack() as stack:
        first, second, late = sockets = peers(stack)
        opts = options(net.interfaces(), sockets)
        watch = stack.enter_context(ab.discover(ab.Transport.NET, filter=valid, net=opts, interactive=True))
        timer = Timer(3, watch.close)
        timer.start()
        stack.callback(timer.cancel)
        answer(first, b"wrong")
        answer(second, b"valid")
        assert next(watch).detail.port == second.getsockname()[1]
        assert next(watch, None) is None
        check_cancelled(late)


def test_async_interface_bound_fallbacks():
    async def run():
        with ExitStack() as stack:
            first, second, late = sockets = peers(stack)
            opts = options(await net.async_interfaces(), sockets)
            async with await ab.async_discover_net(opts, valid, interactive=True) as watch:
                await asyncio.to_thread(answer, first, b"wrong")
                await asyncio.to_thread(answer, second, b"valid")
                assert (await asyncio.wait_for(watch.__anext__(), 2)).detail.port == second.getsockname()[1]
                with pytest.raises(StopAsyncIteration):
                    await asyncio.wait_for(watch.__anext__(), 2)
                await asyncio.to_thread(check_cancelled, late)
    asyncio.run(run())


@pytest.mark.skipif(sys.platform != "linux", reason="Linux rejects UDP sends to port zero")
def test_async_backend_error_is_delivered_to_iterator():
    opts = ab.NetDiscoveryOptions(
        bind=ab.NetworkBinding(local_ip="127.0.0.1"),
        udp_probes=(ab.UdpProbeSpec(0, b"x", ab.UdpProbeTarget.UNICAST, "127.0.0.1"),),
    )
    with ab.discover_net(opts) as watch:
        with pytest.raises(ab.InvalidArgError, match="Invalid argument"):
            next(watch)
        assert next(watch, None) is None


@pytest.mark.parametrize("target", [{"wifi": ab.WifiHotspotConfig("Station")}, {"binding": ab.NetworkBinding(network_handle=42)}])
def test_desktop_process_route_unsupported(target):
    with pytest.raises(ab.UnsupportedError):
        net.ProcessNetworkBinding.acquire(**target)
    with pytest.raises(ab.UnsupportedError):
        asyncio.run(net.ProcessNetworkBinding.acquire_async(**target))


def test_process_route_retries_failed_close(monkeypatch):
    from allblue import process_network as module
    from types import SimpleNamespace
    import ctypes as ctypes

    calls = []
    def release(handle):
        calls.append(handle.value)
        return -9 if len(calls) == 1 else 0
    monkeypatch.setattr(module.abi, "library", lambda: SimpleNamespace(
        allblue_process_network_free=lambda _: None, allblue_process_network_release=release))
    lease = net.ProcessNetworkBinding(ctypes.c_void_p(42))
    with pytest.raises(ab.IoError):
        lease.close()
    with lease:
        assert calls == [42]
    lease.close()
    assert calls == [42, 42]
