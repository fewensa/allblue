import asyncio
import socket
import threading

import pytest

from allblue import (ALLBlue, AsyncBleChannel, BleChannel, BleMtu, BleProfileInfo, CustomDriver, CustomEndpoint,
                     DisconnectKind, DisconnectedError, DriverFraming, DriverOwnership, DriverWriteResult,
                     IoError, OpenRetry, PacketTooBigError, StatusCode, TimeoutError, WriteConfirmation, WriteMode,
                     WriteOutcome)


class Echo(CustomDriver):
    observes_submission = True
    confirmation = WriteConfirmation.OS_ACCEPTED
    max_packet_size = 3

    def __init__(self):
        self.attachments = []
        self.detached = []
        self.closed = 0
        self.frames = []

    def attach(self, sink):
        self.attachments.append(sink)

    def detach(self, sink):
        self.detached.append(sink)

    def write_packet(self, data, control):
        self.control = control
        self.frames.append(data)
        control.submitted()
        self.attachments[-1].push_data(data)
        return len(data)

    def close(self):
        self.closed += 1


def test_borrowed_driver_detaches_each_attachment_and_cancels_stale_sink():
    driver = Echo()
    ep = CustomEndpoint(driver)
    with ALLBlue.open(ep) as first, ALLBlue.open(ep) as second:
        assert not isinstance(first, BleChannel)
        first.close()
        assert driver.detached == [driver.attachments[0]]
        with pytest.raises(DisconnectedError):
            driver.attachments[0].push_data(b"late")
        events = []
        report = second.write_report(b"12345", on_submitted=lambda: events.append(1))
        assert report.outcome == WriteOutcome.SUCCESS and report.confirmed_bytes == 5
        assert report.confirmation == WriteConfirmation.OS_ACCEPTED and events == [1]
        assert driver.frames == [b"123", b"45"] and second.read_exact(5) == b"12345"
        with pytest.raises(RuntimeError):
            driver.control.submitted()
        driver.attachments[1].disconnect(DisconnectKind.NETWORK_LOST)
        assert second.disconnect_reason.kind == DisconnectKind.NETWORK_LOST
    assert driver.detached == driver.attachments and driver.closed == 0


def test_transferred_failure_and_partial_writes():
    class Failed(Echo):
        def attach(self, sink):
            super().attach(sink)
            raise IoError("vendor attach failed")

    driver = Failed()
    with pytest.raises(IoError):
        ALLBlue.open(CustomEndpoint(driver, DriverOwnership.TRANSFERRED), retry=OpenRetry(5, 0, 1))
    assert len(driver.attachments) == 1 and driver.attachments == driver.detached and driver.closed == 1

    class Partial(Echo):
        def write_packet(self, data, control):
            control.submitted()
            return DriverWriteResult(1, StatusCode.IO, delivery_unknown=True)
    with ALLBlue.open(CustomEndpoint(Partial())) as ch:
        r = ch.write_report(b"1234")
        assert (r.outcome, r.confirmed_bytes, r.submitted_unknown_bytes, r.unsubmitted_bytes) == (
            WriteOutcome.FAILURE, 1, 2, 1)


def test_existing_datagram_socket_preserves_message_and_owner():
    class SocketDriver(Echo):
        framing = DriverFraming.DATAGRAM
        max_packet_size = 32
        def write_packet(self, data, control):
            n = client.send(data)
            control.submitted()
            return n

    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as peer, socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as client:
        peer.bind(("127.0.0.1", 0))
        peer.settimeout(1)
        client.connect(peer.getsockname())
        with ALLBlue.open(CustomEndpoint(SocketDriver())) as ch:
            ch.write(b"one")
            with pytest.raises(PacketTooBigError):
                ch.write(b"x" * 33)
            ch.write(b"")
        client.send(b"still owned")
        assert [peer.recv(64) for _ in range(3)] == [b"one", b"", b"still owned"]


def test_deadline_releases_caller_and_cleans_late_transfer():
    release, closed = threading.Event(), threading.Event()

    class Slow(Echo):
        def attach(self, sink):
            super().attach(sink)
            assert release.wait(2)
        def close(self):
            super().close()
            closed.set()
    driver = Slow()
    try:
        with pytest.raises(TimeoutError):
            ALLBlue.open(CustomEndpoint(driver, DriverOwnership.TRANSFERRED), retry=OpenRetry(4, 0, .1))
    finally:
        release.set()
    assert closed.wait(2)
    assert driver.detached == driver.attachments and len(driver.attachments) == driver.closed == 1


def test_gatt_provider_uses_existing_async_ble_surface():
    class Provider:
        observes_mtu = True
        def profile_info(self):
            return BleProfileInfo("fff0", "fff1", "fff2", None, True, WriteMode.CHUNKED)
        def read_value(self, characteristic_uuid, service_uuid, timeout):
            assert service_uuid.startswith("0000fff0") and characteristic_uuid.startswith("0000fff1")
            return b"vendor"
        def mtu(self, peer_limit):
            return BleMtu(64, 61, peer_limit, min(peer_limit or 61, 61))

    async def run():
        driver = Echo()
        driver.gatt = Provider()
        ch = await ALLBlue.open_async(CustomEndpoint(driver, DriverOwnership.TRANSFERRED))
        async with ch:
            assert isinstance(ch, AsyncBleChannel)
            assert (await ch.profile_info()).service_uuid.startswith("0000fff0")
            assert (await ch.mtu()).effective_payload == 61
            assert await ch.read_characteristic("fff1", "fff0") == b"vendor"
        assert driver.closed == 1
    asyncio.run(run())


def test_active_driver_write_and_future_write_use_separate_cutoffs():
    waiting = threading.Event()

    class Held(Echo):
        def write_packet(self, data, control):
            if data != b"old":
                return super().write_packet(data, control)
            control.submitted()
            waiting.set()
            import time
            deadline = time.monotonic() + 2
            while not control.cancelled:
                assert time.monotonic() < deadline
                time.sleep(.002)
            return DriverWriteResult(1, StatusCode.CANCELLED, True)

    async def run():
        async with await ALLBlue.open_async(CustomEndpoint(Held())) as ch:
            active = asyncio.create_task(ch.write_report(b"old"))
            assert await asyncio.to_thread(waiting.wait, 2)
            queued = ch.write_report(b"late")
            await ch.cancel_writes()
            first, second = await asyncio.gather(active, queued)
            assert first.outcome == second.outcome == WriteOutcome.CANCELLED
            assert (first.confirmed_bytes, first.submitted_unknown_bytes) == (1, 2)
            assert second.unsubmitted_bytes == 4
            assert (await ch.write_report(b"new")).outcome == WriteOutcome.SUCCESS

    asyncio.run(run())
