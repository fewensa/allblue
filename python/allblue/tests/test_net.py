import asyncio
import socket
from contextlib import contextmanager
from threading import Timer

import pytest

import allblue as ab


HOST = "127.0.0.1"
QUERY = b"q\x00?"
REPLY = b"r\x00!"


@contextmanager
def peer(udp):
    kind = socket.SOCK_DGRAM if udp else socket.SOCK_STREAM
    with socket.socket(socket.AF_INET, kind) as sock:
        sock.bind((HOST, 0))
        sock.settimeout(4)
        if not udp:
            sock.listen()
        yield sock, sock.getsockname()[1]


def reply(sock, udp):
    if udp:
        data, address = sock.recvfrom(1024)
        assert data == QUERY
        sock.sendto(REPLY, address)
    else:
        conn, _ = sock.accept()
        with conn:
            conn.settimeout(4)
            data = bytearray()
            while len(data) < len(QUERY):
                part = conn.recv(len(QUERY) - len(data))
                assert part
                data.extend(part)
            assert data == QUERY
            conn.sendall(REPLY)


def endpoint(udp, port):
    binding = ab.NetworkBinding(local_ip=HOST)
    if udp:
        return ab.UdpEndpoint(HOST, port, bind=binding)
    return ab.TcpEndpoint(HOST, port, bind=binding)


@pytest.mark.parametrize("udp", [False, True], ids=["tcp", "udp"])
def test_open(udp):
    with peer(udp) as (sock, port):
        opener = ab.open_udp if udp else ab.open_tcp
        with opener(endpoint(udp, port)) as ch:
            ch.write(QUERY)
            reply(sock, udp)
            assert ch.read_exact(len(REPLY)) == REPLY


@pytest.mark.parametrize("udp", [False, True], ids=["tcp", "udp"])
def test_async_open(udp):
    async def run():
        with peer(udp) as (sock, port):
            opener = ab.async_open_udp if udp else ab.async_open_tcp
            async with await opener(endpoint(udp, port)) as ch:
                await ch.write(QUERY)
                await asyncio.to_thread(reply, sock, udp)
                assert await ch.read_exact(len(REPLY)) == REPLY

    asyncio.run(run())


def options(udp, port):
    binding = ab.NetworkBinding(local_ip=HOST)
    if udp:
        probe = ab.UdpProbeSpec(port, QUERY, ab.UdpProbeTarget.UNICAST, HOST)
        return ab.NetDiscoveryOptions(bind=binding, udp_probes=(probe,))
    return ab.NetDiscoveryOptions(bind=binding, tcp_candidates=((HOST, port),))


def verify(device, udp, port):
    assert device.transport == ab.Transport.NET
    detail = device.detail
    assert (detail.host, detail.port) == (HOST, port)
    if udp:
        assert detail.protocol == ab.NetProtocol.UDP
        assert detail.raw_probe_response == REPLY
        assert device.to_endpoint() == ab.UdpEndpoint(HOST, port, bind=detail.bind)
    else:
        assert detail.protocol == ab.NetProtocol.TCP
        assert device.to_endpoint() == ab.TcpEndpoint(HOST, port, bind=detail.bind)


@pytest.mark.parametrize("udp", [False, True], ids=["tcp_candidate", "udp_probe"])
def test_discovery(udp):
    with peer(udp) as (sock, port), ab.discover_net(options(udp, port)) as devices:
        if udp:
            reply(sock, udp)
        timer = Timer(4, devices.close)
        timer.start()
        try:
            dev = next(devices)
        finally:
            timer.cancel()
    verify(dev, udp, port)


@pytest.mark.parametrize("udp", [False, True], ids=["tcp_candidate", "udp_probe"])
def test_async_discovery(udp):
    async def run():
        with peer(udp) as (sock, port):
            async with await ab.async_discover_net(options(udp, port)) as devices:
                if udp:
                    await asyncio.to_thread(reply, sock, udp)
                dev = await asyncio.wait_for(devices.__anext__(), 4)
            verify(dev, udp, port)

    asyncio.run(run())


def test_udp_packet_includes_reply_endpoint():
    with peer(True) as (sock, port), ab.open_udp(endpoint(True, port)) as ch, ch.watch_packets() as packets:
        ch.write(QUERY)
        reply(sock, True)
        timer = Timer(4, packets.close)
        timer.start()
        try:
            packet = next(packets)
        finally:
            timer.cancel()
        assert (packet.data, packet.kind) == (REPLY, ab.PacketKind.DATA)
        assert (packet.remote_ip, packet.remote_port, packet.source) == (HOST, port, f"{HOST}:{port}")


def test_connected_tcp_snapshot_sync_and_async():
    def verify(ch, conn):
        info = ch.net_info()
        assert (info.local_ip, info.local_port) == conn.getpeername()
        assert (info.remote_ip, info.remote_port) == conn.getsockname()

    with peer(False) as (sock, port), ab.open(endpoint(False, port)) as ch:
        conn, _ = sock.accept()
        with conn:
            verify(ch, conn)

    async def run():
        with peer(False) as (sock, port):
            async with await ab.open_async(endpoint(False, port)) as ch:
                conn, _ = sock.accept()
                with conn:
                    verify(ch, conn)

    asyncio.run(run())
    with peer(True) as (_, port), ab.open(endpoint(True, port)) as ch:
        assert ch.net_info() is None


def test_discovery_state_overlapping_leases():
    with peer(True) as (_, port), ab.watch_discovery_state(ab.Transport.NET) as states:
        timer = Timer(4, states.close)
        timer.start()
        try:
            assert next(states) is False
            with ab.discover_net(options(True, port)):
                assert next(states) is True
                with ab.discover_net(options(True, port)):
                    assert ab.ALLBlue.is_discovering(ab.Transport.NET)
                assert ab.is_discovering()
            assert next(states) is False
        finally:
            timer.cancel()


def test_async_discovery_state_and_cancellation():
    async def run():
        with peer(False) as (_, port):
            async with ab.ALLBlue.watch_discovery_state(ab.Transport.NET) as states:
                assert await asyncio.wait_for(states.__anext__(), 4) is False
                async with await ab.async_discover_net(options(False, port)):
                    assert await asyncio.wait_for(states.__anext__(), 4) is True
                    assert await asyncio.wait_for(states.__anext__(), 4) is False
                waiter = asyncio.create_task(states.__anext__())
                await asyncio.sleep(0)
                waiter.cancel()
                with pytest.raises(asyncio.CancelledError):
                    await waiter
                with pytest.raises(StopAsyncIteration):
                    await asyncio.wait_for(states.__anext__(), 4)

    asyncio.run(run())
