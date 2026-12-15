import asyncio
import os
import socket
from contextlib import contextmanager
from threading import Event, Timer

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


@pytest.mark.skipif("ALLBLUE_HOTSPOT_TCP_PORT" not in os.environ, reason="requires scripts/test-hotspot-open.py")
@pytest.mark.parametrize("asynchronous", [False, True], ids=["sync", "async"])
def test_shared_hotspot(asynchronous):
    wifi = ab.WifiHotspotConfig("Printer")
    tcp = ab.TcpEndpoint(HOST, int(os.environ["ALLBLUE_HOTSPOT_TCP_PORT"]), wifi=wifi)
    udp = ab.UdpEndpoint(HOST, int(os.environ["ALLBLUE_HOTSPOT_UDP_PORT"]), wifi=wifi)

    async def exercise():
        async with await ab.open_async(tcp, interactive=True) as stream:
            async with await ab.open_async(udp) as datagrams:
                await stream.write(b"T")
                await stream.close()
                await datagrams.write(b"U")

    if asynchronous:
        asyncio.run(exercise())
    else:
        with ab.open(tcp, interactive=True) as stream, ab.open(udp) as datagrams:
            stream.write(b"T")
            stream.close()
            datagrams.write(b"U")


def test_hotspot_and_binding_conflict():
    wifi = ab.WifiHotspotConfig("Printer")
    bind = ab.NetworkBinding(local_ip=HOST)
    for ep in (ab.TcpEndpoint(HOST, 9100, bind=bind, wifi=wifi),
               ab.UdpEndpoint(HOST, 9101, bind=bind, wifi=wifi)):
        with pytest.raises(ab.InvalidArgError):
            ab.open(ep)
        with pytest.raises(ab.InvalidArgError):
            asyncio.run(ab.open_async(ep))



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
        with opener(endpoint(udp, port), retry=ab.OpenRetry(2, 0, 3), interactive=True) as ch:
            ch.write(QUERY)
            reply(sock, udp)
            assert ch.read_exact(len(REPLY)) == REPLY


@pytest.mark.parametrize("udp", [False, True], ids=["tcp", "udp"])
def test_async_open(udp):
    async def run():
        with peer(udp) as (sock, port):
            opener = ab.async_open_udp if udp else ab.async_open_tcp
            async with await opener(endpoint(udp, port), retry=ab.OpenRetry(2, 0, 3), interactive=True) as ch:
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


def test_async_net_discovery_closes_watcher_after_startup_cancellation(monkeypatch):
    from allblue import client, net
    from allblue.watcher import DeviceWatcher, _Inbox

    async def run():
        started, closed = asyncio.Event(), asyncio.Event()
        release = Event()
        loop = asyncio.get_running_loop()
        watcher = DeviceWatcher(_Inbox(), closed.set, ())
        config = options(False, 9100)
        received = []

        def accept(device):
            return True

        def start(options, predicate, *, interactive):
            received.append((options, predicate, interactive))
            loop.call_soon_threadsafe(started.set)
            assert release.wait(5)
            return watcher

        monkeypatch.setattr(net, "discover_net", start)
        monkeypatch.setattr(client, "discover_net", start)
        task = asyncio.create_task(ab.async_discover_net(config, accept, interactive=True))
        try:
            await asyncio.wait_for(started.wait(), 3)
            task.cancel()
            with pytest.raises(ab.ALLBlueCancelledError):
                await task
            assert not closed.is_set()
        finally:
            release.set()
        await asyncio.wait_for(closed.wait(), 3)
        assert received == [(config, accept, True)]

    asyncio.run(run())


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


def test_terminal_reason_matches_state_and_survives_release():
    for peer_closed in (True, False):
        with peer(False) as (server, port):
            with ab.open(endpoint(False, port)) as ch:
                connection, _ = server.accept()
                with connection, ch.watch_state() as states:
                    assert ch.state == ab.ConnectionState.CONNECTED
                    assert ch.disconnect_reason is None
                    if peer_closed:
                        connection.shutdown(socket.SHUT_WR)
                    else:
                        ch.close()
                    events = list(states)
                    assert events[-1] == ab.ConnectionState.DISCONNECTED
                    assert events.count(ab.ConnectionState.DISCONNECTED) == 1
                    kind = ab.DisconnectKind.PEER_CLOSED if peer_closed else ab.DisconnectKind.LOCAL_CLOSE
                    assert ch.disconnect_reason.kind == kind
            assert ch.disconnect_reason.kind == kind


@pytest.mark.parametrize("udp", [False, True])
def test_report_and_scheduled_write_cutoff(udp):
    from concurrent.futures import ThreadPoolExecutor
    from threading import Event

    async def run():
        with peer(udp) as (server, port):
            async with await ab.open_async(endpoint(udp, port)) as ch:
                calls = []
                delayed = ch.write_report(b"old", on_submitted=lambda: calls.append("stale"))
                legacy = ch.write(b"old-write")
                await ch.cancel_writes()
                report = await delayed
                assert (report.status, report.outcome, report.confirmed_bytes, report.unsubmitted_bytes) == (
                    ab.StatusCode.CANCELLED, ab.WriteOutcome.CANCELLED, 0, 3)
                with pytest.raises(ab.ALLBlueCancelledError):
                    await legacy

                # Hold the only executor thread after the application has scheduled the write.
                loop = asyncio.get_running_loop()
                pool = ThreadPoolExecutor(max_workers=1)
                loop.set_default_executor(pool)
                release = Event()
                stalled = loop.run_in_executor(None, release.wait, 3)
                try:
                    pending = asyncio.create_task(ch.write_report(b"held"))
                    await asyncio.sleep(0)
                    await ch.cancel_writes()
                finally:
                    release.set()
                await stalled
                assert (await pending).confirmed_bytes == 0
                fresh = await ch.write_report(QUERY, on_submitted=lambda: calls.append("sent"))
                assert fresh.outcome == ab.WriteOutcome.SUCCESS
                assert fresh.confirmation == ab.WriteConfirmation.OS_ACCEPTED
                assert fresh.observes_submission and fresh.confirmed_bytes == len(QUERY)
                assert fresh.submitted_unknown_bytes == fresh.unsubmitted_bytes == 0
                assert calls == ["sent"]
                await asyncio.to_thread(reply, server, udp)
                assert await ch.read_exact(len(REPLY)) == REPLY
    asyncio.run(asyncio.wait_for(run(), 8))


def test_cancel_active_write_reports_the_prefix_received_by_tcp_peer():
    from concurrent.futures import ThreadPoolExecutor

    with peer(False) as (server, port), ab.open(endpoint(False, port)) as ch:
        sock, _ = server.accept()
        with sock, ThreadPoolExecutor(max_workers=1) as pool:
            sock.settimeout(3)
            ch.set_custom_flow(ab.CustomFlowConfig(lambda _: ab.FlowDecision(), initial_credits=1, initial_mtu=2))
            calls = []
            write = pool.submit(ch.write_report, b"abcd", ab.WriteMode.CUSTOM_FLOW,
                                on_submitted=lambda: calls.append("stale"))
            try:
                assert sock.recv(1) == b"a"
                assert sock.recv(1) == b"b"
                ch.cancel_writes()
                report = write.result(3)
                assert report.outcome == ab.WriteOutcome.CANCELLED
                assert report.confirmed_bytes == report.unsubmitted_bytes == 2
                assert report.submitted_unknown_bytes == 0
                assert not calls
                assert ch.write_report(b"X", ab.WriteMode.CHUNKED).confirmed_bytes == 1
                assert sock.recv(1) == b"X"
            finally:
                ch.cancel_writes()
