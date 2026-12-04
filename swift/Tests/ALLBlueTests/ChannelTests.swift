import CALLBlue
import Foundation
import XCTest
@testable import ALLBlue

final class ChannelTests: XCTestCase, @unchecked Sendable {
    func testDiscoveryAndWriteOptions() async throws {
        let request = ALLBlueEndpoint.ble(deviceId: "example", serviceSelectionOrder: .declarationOrder)
        // Inspect the exact C struct while its borrowed fields are live.
        XCTAssertThrowsError(try request.open { kind, typed, _ in
            XCTAssertEqual(kind, .ble)
            let options = typed.assumingMemoryBound(to: allblue_ble_open_opts_t.self)
            XCTAssertEqual(options.pointee.service_selection_order, BleServiceSelectionOrder.declarationOrder.rawValue)
            return ALLBLUE_ERR_UNSUPPORTED
        })
        let channel = try Loopback().open()
        defer { channel.close() }
        for response in [true, false] {
            do {
                try await channel.write(Data([1]), withResponse: response, characteristicUuid: "invalid-uuid")
                XCTFail("Expected invalid GATT characteristic")
            } catch let error as ALLBlueError { XCTAssertEqual(error.code, .invalidArgument) }
        }
    }

    func testFlowControlFramesAreTaggedAndExcludedFromReads() async throws {
        let driver = Loopback()
        let channel = try driver.open()
        defer { channel.close() }
        var packets = channel.watchPackets().makeAsyncIterator()
        driver.credit([1, 2])
        try await channel.write(Data([3, 4]))
        let flow = await packets.next()
        let data = await packets.next()
        XCTAssertEqual(flow?.kind, .flowControl)
        XCTAssertEqual(flow?.data, Data([1, 2]))
        XCTAssertEqual(data?.kind, .data)
        XCTAssertEqual(try channel.tryRead(), Data([3, 4]))
    }

    func testPacketBoundaries() async throws {
        let channel = try Loopback().open()
        defer { channel.close() }
        var packets = channel.watchPackets().makeAsyncIterator()
        let expected = [Data([1, 2]), Data([3, 4, 5])]
        for payload in expected { try await channel.write(payload) }
        channel.close()
        var received: [Data] = []
        while let packet = await packets.next() {
            received.append(packet.data)
            XCTAssertNil(packet.serviceUuid)
            XCTAssertNil(packet.characteristicUuid)
        }
        XCTAssertEqual(received, expected)
    }

    func testDiscoveredUsbEndpointPreservesId() throws {
        try "usb:port-2".withCString { id in
            var raw = allblue_device_t()
            raw.id = id
            raw.transport = Transport.usb.rawValue
            let device = try XCTUnwrap(ALLBlueDevice(raw))
            guard case let .usb(_, _, _, _, _, _, _, _, deviceId, _, _, _, _) = device.toEndpoint() else {
                return XCTFail("Expected USB endpoint")
            }
            XCTAssertEqual(deviceId, device.id)
        }
    }

    func testIndependentWatchersAndFullDuplex() async throws {
        let channel = try Loopback().open()
        defer { channel.close() }
        XCTAssertEqual(channel.state, .connected)
        XCTAssertNil(channel.disconnectReason)
        XCTAssertEqual(channel.maxPacketSize, 512)
        var a = channel.watch().makeAsyncIterator()
        var b = channel.watch(queueCapacity: 8).makeAsyncIterator()
        var states = channel.watchState().makeAsyncIterator()
        let old = Data([0, 1])
        try await channel.write(old, mode: .singlePacket)
        try channel.clearReadBuffer()
        XCTAssertTrue(try channel.tryRead().isEmpty)

        let payload = Data(0..<64)
        async let incoming = channel.readExact(length: payload.count, timeout: 1)
        async let outgoing: Void = Self.delayedWrite(payload, channel)
        let (reply, _) = try await (incoming, outgoing)
        XCTAssertEqual(reply, payload)
        channel.close()
        for expected in [old, payload] {
            let fromA = try await a.next()
            let fromB = try await b.next()
            XCTAssertEqual(fromA, expected)
            XCTAssertEqual(fromB, expected)
        }
        let end = try await a.next()
        XCTAssertNil(end)
        var observed: [ConnectionState] = []
        while let state = await states.next() {
            if state == .disconnected { XCTAssertEqual(channel.disconnectReason?.kind, .localClose) }
            observed.append(state)
        }
        XCTAssertEqual(observed.last, .disconnected)
        XCTAssertEqual(observed.filter { $0 == .disconnected }.count, 1)
        XCTAssertEqual(channel.state, .disconnected)
        XCTAssertEqual(channel.disconnectReason?.kind, .localClose)
    }

    func testCancelledAdmissionRetainsUnsubmittedBytes() async throws {
        let channel = try Loopback().open()
        defer { channel.close() }
        let payload = Data([1, 2, 3])
        let admitted = try channel.prepareWrite()
        try channel.cancelWrites()
        let old = try admitted.execute(payload, mode: .default)
        XCTAssertEqual(old.outcome, .cancelled)
        XCTAssertEqual(old.confirmedBytes, 0)
        XCTAssertEqual(old.unsubmittedBytes, payload.count)
        XCTAssertEqual(old.error?.code, .cancelled)
        XCTAssertTrue(try channel.tryRead().isEmpty)

        let next = try await channel.writeReport(payload) { XCTFail("Opaque driver reported submission") }
        XCTAssertEqual(next.outcome, .success)
        XCTAssertEqual(next.confirmedBytes, payload.count)
        XCTAssertEqual(next.confirmation, .driverAccepted)
        XCTAssertFalse(next.observesSubmission)
        let received = try await channel.readExact(length: payload.count)
        XCTAssertEqual(received, payload)
    }

    private static func delayedWrite(_ payload: Data, _ channel: ALLBlueChannel) async throws {
        try await Task.sleep(nanoseconds: 20_000_000)
        try await channel.write(payload)
    }

    func testPacketModesAndParserReplacement() async throws {
        let driver = Loopback()
        let channel = try driver.open()
        defer { channel.close() }
        XCTAssertEqual(WriteMode.customFlow.rawValue, 1000)
        XCTAssertEqual(BleProfile.custom.rawValue, 1000)
        let bulk = Data(repeating: 7, count: 1024 * 1024)
        try await channel.write(bulk, mode: .chunked)
        let echo = try await channel.readExact(length: bulk.count)
        XCTAssertEqual(echo, bulk)
        driver.credit([2, 3, 0])
        driver.credit([1, 2])
        try await channel.write(Data(0..<5), mode: .ivtFf03)
        XCTAssertEqual(driver.packets.suffix(2), [3, 2])
        let first = try await channel.read(maxBytes: 2)
        XCTAssertEqual(first, Data(0..<2))
        XCTAssertEqual(try channel.tryRead(), Data(2..<5))

        try channel.setCustomFlow(.init { bytes in
            FlowDecision(creditDelta: Int32(bytes[0]), newMtu: Int32(bytes[1]))
        })
        for _ in 0..<20_000 { driver.credit([1, 2]) }
        try await channel.write(Data(0..<5), mode: .customFlow)
        XCTAssertEqual(driver.packets.suffix(3), [2, 2, 1])
        try channel.setCustomFlow(nil)
        do {
            try await channel.write(Data([0]), mode: .customFlow)
            XCTFail("Unconfigured custom flow succeeded")
        } catch let error as ALLBlueError {
            XCTAssertEqual(error.code, .unsupported)
            XCTAssertFalse(error.message.isEmpty)
        }
    }

    func testCancellingWatchDetachesWithoutClosingChannel() async throws {
        let channel = try Loopback().open()
        defer { channel.close() }
        var previousID: UInt64 = 0
        try check(allblue_channel_watch(try channel.native.acquire().pointer, { _, _, _ in }, nil, &previousID))
        try check(allblue_channel_unwatch(try channel.native.acquire().pointer, previousID))
        let stream = channel.watch()
        let task = Task {
            for try await _ in stream {}
        }
        task.cancel()
        try await task.value
        // The termination handler schedules unwatch on the I/O queue. Fence
        // that queue, then ask the native registry about this subscription.
        await withCheckedContinuation { done in ioQueue.async(flags: .barrier) { done.resume() } }
        XCTAssertEqual(allblue_channel_unwatch(try channel.native.acquire().pointer, previousID + 1), ALLBLUE_ERR_NOT_FOUND)
        XCTAssertEqual(allblue_channel_unwatch(try channel.native.acquire().pointer, previousID + 2), ALLBLUE_ERR_NOT_FOUND)
        try await channel.write(Data([42]))
        XCTAssertEqual(try channel.tryRead(), Data([42]))
    }

    func testCloseReleasesDriverWhileWrapperIsAlive() throws {
        var driver: Loopback? = Loopback()
        weak var retained = driver
        let channel = try driver!.open()
        driver = nil
        XCTAssertNotNil(retained)
        channel.close()
        XCTAssertNil(retained)
        XCTAssertEqual(channel.state, .disconnected)
    }

    func testCancelPendingRead() async throws {
        let channel = try Loopback().open()
        defer { channel.close() }
        let reader = Task { try await channel.read(maxBytes: 1, timeout: 5) }
        try await Task.sleep(nanoseconds: 50_000_000)
        let start = DispatchTime.now().uptimeNanoseconds
        reader.cancel()
        do {
            _ = try await reader.value
            XCTFail("Cancelled read returned data")
        } catch is CancellationError {}
        XCTAssertLessThan(DispatchTime.now().uptimeNanoseconds - start, 2_000_000_000)
    }

    func testReadTimeoutAndCloseWakeup() async throws {
        let channel = try Loopback().open()
        do {
            _ = try await channel.readExact(length: 1, timeout: 0.001)
            XCTFail("Read unexpectedly succeeded")
        } catch let error as ALLBlueError { XCTAssertEqual(error.code, .timeout) }
        let reader = Task { try await channel.readExact(length: 1, timeout: 10) }
        try await Task.sleep(nanoseconds: 20_000_000)
        channel.close()
        do {
            _ = try await reader.value
            XCTFail("Read survived disconnect")
        } catch let error as ALLBlueError { XCTAssertEqual(error.code, .disconnected) }
    }
}
