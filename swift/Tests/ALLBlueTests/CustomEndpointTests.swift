import Foundation
import XCTest
@testable import ALLBlue

private class FixtureDriver: TransferableCustomDriver, @unchecked Sendable {
    let maxPacketSize = 64
    let writeReady = true
    private let lock = NSLock()
    private var attachedSink: DriverSink?
    private var counts = (attach: 0, detach: 0, close: 0)
    private let onAttach: @Sendable () throws -> Void
    private let onClose: @Sendable () -> Void
    private let write: (@Sendable (Data, DriverWriteControl) -> DriverWriteResult)?

    init(onAttach: @escaping @Sendable () throws -> Void = {},
         onClose: @escaping @Sendable () -> Void = {},
         write: (@Sendable (Data, DriverWriteControl) -> DriverWriteResult)? = nil) {
        self.onAttach = onAttach
        self.onClose = onClose
        self.write = write
    }

    var sink: DriverSink? { lock.whileLocked { attachedSink } }
    var lifetime: (attach: Int, detach: Int, close: Int) { lock.whileLocked { counts } }

    func attach(_ sink: DriverSink) throws {
        lock.whileLocked { attachedSink = sink; counts.attach += 1 }
        try onAttach()
    }

    func detach(_ sink: DriverSink) {
        lock.whileLocked {
            if attachedSink === sink { attachedSink = nil }
            counts.detach += 1
        }
    }

    func writePacket(_ payload: Data, control: DriverWriteControl) -> DriverWriteResult {
        if let write { return write(payload, control) }
        sink?.push(payload)
        return DriverWriteResult(confirmedBytes: payload.count)
    }

    func close() {
        lock.whileLocked { counts.close += 1 }
        onClose()
    }
}

private final class FixtureGattDriver: FixtureDriver, CustomGatt, @unchecked Sendable {
    let observesMtu = false
    let service = "0000ff00-0000-1000-8000-00805f9b34fb"
    let characteristic = "0000ff02-0000-1000-8000-00805f9b34fb"

    func profileInfo() -> BleProfileInfo {
        BleProfileInfo(serviceUuid: service, writeUuid: characteristic, writeWithResponse: true)
    }

    func readCharacteristic(_ uuid: String, serviceUuid: String?, timeout: TimeInterval) throws -> Data {
        guard uuid == characteristic, serviceUuid == service, timeout == 1 else {
            throw ALLBlueError.invalid("Unexpected GATT request")
        }
        return Data([0, 7, 9])
    }

    func mtu(peerLimit: UInt32?) -> BleMtu { BleMtu(attMtu: 65, peerLimit: peerLimit, effectivePayload: 62) }
}

final class CustomEndpointTests: XCTestCase, @unchecked Sendable {
    func testReceiveStreamsDrainDuringDriverShutdown() async throws {
        let payloads: [Data?] = [nil, Data([1, 0, 3])]
        for fromDriver in [false, true] {
            for payload in payloads {
                try await checkReceiveStreamShutdown(fromDriver: fromDriver, payload: payload)
            }
        }
    }

    private func checkReceiveStreamShutdown(fromDriver: Bool, payload: Data?) async throws {
        let entered = expectation(description: "driver close entered")
        let drained = expectation(description: "byte and packet streams ended")
        let release = DispatchSemaphore(value: 0)
        let marker = UUID().uuidString
        let driver = FixtureDriver(onClose: {
            XCTAssertEqual(Thread.current.threadDictionary[marker] as? Bool, true)
            entered.fulfill()
            XCTAssertEqual(release.wait(timeout: .now() + .seconds(4)), .success)
        })
        let channel = try await ALLBlue.open(CustomEndpoint(driver: driver, ownership: .transferred, framing: .datagram))
        defer { channel.close() }
        let sink = try XCTUnwrap(driver.sink)
        let bytes = channel.watch()
        let packets = channel.watchPackets()
        if let payload { try await channel.write(payload) }

        let closing = Task {
            try await offload {
                let marks = Thread.current.threadDictionary
                marks[marker] = true
                defer { marks.removeObject(forKey: marker) }
                if fromDriver { try sink.disconnect(.networkLost) }
                else { channel.close() }
            }
        }
        let reading = Task {
            var receivedBytes: [Data] = []
            for try await data in bytes { receivedBytes.append(data) }
            var receivedPackets: [Data] = []
            for await packet in packets { receivedPackets.append(packet.data) }
            let expected = payload.map { [$0] } ?? []
            XCTAssertEqual(receivedBytes, expected)
            XCTAssertEqual(receivedPackets, expected)
            drained.fulfill()
        }
        await fulfillment(of: [entered, drained], timeout: 2)
        release.signal()
        reading.cancel()
        try await reading.value
        try await closing.value
        XCTAssertEqual(driver.lifetime.detach, 1)
        XCTAssertEqual(driver.lifetime.close, 1)
    }

    func testBorrowedDriverKeepsDatagramsAndDetaches() async throws {
        let driver = FixtureDriver()
        let channel = try await ALLBlue.open(CustomEndpoint(driver: driver, framing: .datagram))
        defer { channel.close() }
        XCTAssertFalse(channel is ALLBlueBleChannel)
        let stale = try XCTUnwrap(driver.sink)
        var watcher = channel.watchPackets().makeAsyncIterator()
        let left = Data([1, 0, 3]), right = Data([4, 5])
        try await channel.write(left)
        try await channel.write(right)
        let first = await watcher.next()
        let second = await watcher.next()
        XCTAssertEqual(first?.data, left)
        XCTAssertEqual(second?.data, right)

        try stale.disconnect(.networkLost)
        channel.close()
        XCTAssertEqual(channel.disconnectReason?.kind, .networkLost)
        XCTAssertEqual(driver.lifetime.detach, 1)
        XCTAssertEqual(driver.lifetime.close, 0)
        stale.push(Data([0xff]))
        XCTAssertThrowsError(try stale.disconnect(.deviceRemoved)) {
            XCTAssertEqual(($0 as? ALLBlueError)?.code, .disconnected)
        }
    }

    func testTransferClosesFailedAndLateAttachmentsOnce() async throws {
        let failing = FixtureDriver(onAttach: { throw ALLBlueError(code: .permission, message: "Denied") })
        do {
            _ = try await ALLBlue.open(CustomEndpoint(driver: failing, ownership: .transferred),
                retry: OpenRetry(maxAttempts: 2, delay: 0, timeout: 1))
            XCTFail("Failed attach opened")
        } catch let error as ALLBlueError {
            XCTAssertEqual(error.code, .permission)
        }
        XCTAssertEqual(failing.lifetime.attach, 1)
        XCTAssertEqual(failing.lifetime.detach, 1)
        XCTAssertEqual(failing.lifetime.close, 1)

        let started = expectation(description: "driver entered attach")
        let closed = expectation(description: "late transfer closed")
        let release = DispatchSemaphore(value: 0)
        let late = FixtureDriver(onAttach: {
            started.fulfill()
            _ = release.wait(timeout: .now() + .seconds(4))
        }, onClose: { closed.fulfill() })
        let open = Task { try await ALLBlue.open(CustomEndpoint(driver: late, ownership: .transferred)) }
        await fulfillment(of: [started], timeout: 2)
        open.cancel()
        do {
            _ = try await open.value
            XCTFail("Cancelled attach opened")
        } catch is CancellationError {}
        release.signal()
        await fulfillment(of: [closed], timeout: 2)
        XCTAssertEqual(late.lifetime.attach, 1)
        XCTAssertEqual(late.lifetime.detach, 1)
        XCTAssertEqual(late.lifetime.close, 1)
    }

    func testCustomGattExposesTypedReadsAndMtu() async throws {
        let driver = FixtureGattDriver()
        let opened = try await ALLBlue.open(CustomEndpoint(driver: driver))
        defer { opened.close() }
        let channel = try XCTUnwrap(opened as? ALLBlueBleChannel)
        let profile = try await channel.profileInfo()
        XCTAssertEqual(profile.serviceUuid, driver.service)
        XCTAssertEqual(profile.writeUuid, driver.characteristic)
        XCTAssertTrue(profile.writeWithResponse)
        let value = try await channel.readCharacteristic("FF02", serviceUuid: "FF00", timeout: 1)
        let mtu = try await channel.mtu()
        XCTAssertEqual(value, Data([0, 7, 9]))
        XCTAssertEqual(mtu.attMtu, 65)
        XCTAssertEqual(mtu.effectivePayload, 62)
        var updates = channel.watchMtu().makeAsyncIterator()
        do {
            _ = try await updates.next()
            XCTFail("Unsupported MTU observation succeeded")
        } catch let error as ALLBlueError {
            XCTAssertEqual(error.code, .unsupported)
        }
    }

    func testCustomWriteReportRetainsObservedPartialProgress() async throws {
        let driver = FixtureDriver { _, control in
            control.submitted()
            return DriverWriteResult(confirmedBytes: 1, deliveryUnknown: true, error: .io)
        }
        let channel = try await ALLBlue.open(CustomEndpoint(driver: driver, observesSubmission: true))
        defer { channel.close() }
        let observed = expectation(description: "whole packet submitted")
        let result = try await channel.writeReport(Data([17, 18, 19])) { observed.fulfill() }
        await fulfillment(of: [observed], timeout: 1)
        XCTAssertEqual(result.outcome, .failure)
        XCTAssertEqual(result.confirmedBytes, 1)
        XCTAssertEqual(result.submittedUnknownBytes, 2)
        XCTAssertEqual(result.unsubmittedBytes, 0)
        XCTAssertEqual(result.error?.code, .io)
    }
}
