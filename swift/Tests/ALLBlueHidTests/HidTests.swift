import CALLBlueHid
import Foundation
import XCTest
@testable import ALLBlueHid

private final class Driver: @unchecked Sendable {
    private var sink: OpaquePointer?
    private let lock = NSLock()
    private var features: [UInt8: Data] = [:]

    func open() throws -> ALLBlueHidDevice {
        var table = allblue_hid_custom_vtable_t()
        table.struct_size = UInt32(MemoryLayout.size(ofValue: table))
        table.user_data = Unmanaged.passRetained(self).toOpaque()
        table.bind = { ctx, sink in Unmanaged<Driver>.fromOpaque(ctx!).takeUnretainedValue().sink = sink }
        table.write_output = { ctx, id, bytes, n, written in
            let driver = Unmanaged<Driver>.fromOpaque(ctx!).takeUnretainedValue()
            let status = allblue_hid_input_sink_push(driver.sink, id, bytes, n)
            written?.pointee = status == 0 ? n : 0
            return status
        }
        table.send_feature = { ctx, id, bytes, n in
            let driver = Unmanaged<Driver>.fromOpaque(ctx!).takeUnretainedValue()
            driver.lock.whileLocked { driver.features[id] = bytes.map { Data(bytes: $0, count: n) } ?? Data() }
            return 0
        }
        table.get_feature = { ctx, id, buffer, cap, length in
            let driver = Unmanaged<Driver>.fromOpaque(ctx!).takeUnretainedValue()
            guard let data = driver.lock.whileLocked({ driver.features[id] }) else { return -2 }
            guard cap >= data.count else { return -6 }
            if !data.isEmpty { data.copyBytes(to: buffer!, count: data.count) }
            length?.pointee = data.count
            return 0
        }
        table.destroy = { ctx in
            let driver = Unmanaged<Driver>.fromOpaque(ctx!).takeRetainedValue()
            allblue_hid_input_sink_free(driver.sink)
        }
        var pointer: OpaquePointer?
        try check(allblue_hid_open_custom(&table, &pointer))
        return ALLBlueHidDevice(pointer!)
    }
}

final class HidTests: XCTestCase, @unchecked Sendable {
    func testBoundedOpenPreservesTerminalErrorsAndTaskCancellation() async throws {
        let missing = "allblue-missing-\(UUID())".withCString { id in
            var raw = allblue_hid_info_t()
            raw.id = id
            raw.path = id
            return ALLBlueHidInfo(raw)!
        }
        let retry = HidOpenRetry(maxAttempts: 2, delay: 0.1, timeout: 1)
        do {
            _ = try await ALLBlueHidDevice.open(missing, retry: retry)
            XCTFail("Unexpected HID device")
        } catch let error as ALLBlueHidError { XCTAssertEqual(error.code, .notFound) }
        do {
            _ = try await ALLBlueHidDevice.open(missing, retry: .init(maxAttempts: 0, delay: 0, timeout: 1))
            XCTFail("Accepted zero attempts")
        } catch let error as ALLBlueHidError { XCTAssertEqual(error.code, .invalidArgument) }
        let task = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return try await ALLBlueHidDevice.open(missing, retry: retry)
        }
        do {
            _ = try await task.value
            XCTFail("Opened after cancellation")
        } catch is CancellationError {}
    }

    func testReportIdsAndIndependentInput() async throws {
        let device = try Driver().open()
        defer { device.close() }
        let stream = device.watchInputReports()
        let received = expectation(description: "Three complete input reports")
        let watcher = Task {
            var reports: [HidInputReport] = []
            for try await report in stream {
                reports.append(report)
                if reports.count == 3 { received.fulfill() }
            }
            return reports
        }
        for id: UInt8 in [0, 2, 255] {
            let data = Data([0, id])
            try await device.writeOutputReport(reportId: id, data: data)
            do {
                _ = try await device.readInputReport(maxBytes: 1, timeout: 0)
                XCTFail("Truncated input report")
            } catch let error as ALLBlueHidError { XCTAssertEqual(error.code, .packetTooBig) }
            let report = try await device.readInputReport(maxBytes: data.count)
            XCTAssertEqual(report, HidInputReport(reportId: id, data: data))
            try await device.sendFeatureReport(reportId: id, data: data)
            let feature = try await device.getFeatureReport(reportId: id)
            XCTAssertEqual(feature, data)
        }
        await fulfillment(of: [received], timeout: 2)
        device.close()
        let reports = try await watcher.value
        XCTAssertEqual(reports, [0, 2, 255].map { HidInputReport(reportId: $0, data: Data([0, $0])) })
    }

    func testClearDiscardsQueuedInput() async throws {
        let device = try Driver().open()
        defer { device.close() }
        try await device.writeOutputReport(reportId: 1, data: Data([1]))
        try device.clearReadBuffer()
        try await device.writeOutputReport(reportId: 2, data: Data([2]))
        let report = try await device.readInputReport(timeout: 0)
        XCTAssertEqual(report, HidInputReport(reportId: 2, data: Data([2])))
    }

    func testEmptyReportAndCloseWakesReader() async throws {
        let device = try Driver().open()
        try await device.writeOutputReport(reportId: 2, data: Data())
        let empty = try await device.readInputReport()
        XCTAssertEqual(empty, HidInputReport(reportId: 2, data: Data()))
        let read = Task { try await device.readInputReport(timeout: -1) }
        try await Task.sleep(nanoseconds: 20_000_000)
        device.close()
        do {
            _ = try await read.value
            XCTFail("Read survived disconnect")
        } catch let error as ALLBlueHidError { XCTAssertEqual(error.code, .disconnected) }
    }

    func testOutputReportsCarryIDAndRetainCutoffWithoutAffectingOtherReports() async throws {
        let device = try Driver().open()
        defer { device.close() }
        let data = Data([4, 5, 6])
        let ticket = try device.prepareOutput()
        try device.cancelWrites()
        let old = try ticket.execute(reportId: 7, data: data)
        XCTAssertEqual(old.reportId, 7)
        XCTAssertEqual(old.outcome, .cancelled)
        XCTAssertEqual(old.error?.code, .cancelled)
        XCTAssertEqual(old.confirmedBytes, 0)
        XCTAssertEqual(old.unsubmittedBytes, data.count)

        let fresh = try await device.writeReport(reportId: 4, data: data) { XCTFail("Opaque driver reported submission") }
        XCTAssertEqual(fresh.reportId, 4)
        XCTAssertEqual(fresh.outcome, .success)
        XCTAssertEqual(fresh.confirmedBytes, data.count)
        XCTAssertEqual(fresh.confirmation, .driverAccepted)
        XCTAssertFalse(fresh.observesSubmission)
        try await device.sendFeatureReport(reportId: 9, data: data)
        let input = try await device.readInputReport()
        let feature = try await device.getFeatureReport(reportId: 9)
        XCTAssertEqual(input, HidInputReport(reportId: 4, data: data))
        XCTAssertEqual(feature, data)
    }
}


#if os(macOS) || os(Linux)
extension HidTests {
    func testSnapshotScanAndOpenMissingDevice() async throws {
        let devices = try await ALLBlueHidDevice.devices { _ in false }
        XCTAssertTrue(devices.isEmpty)
        final class Token: Sendable {}
        var token: Token? = Token()
        weak var retained = token
        let stream = ALLBlueHidDevice.discover { [token] _ in token == nil }
        token = nil
        let scan = Task { for try await _ in stream {} }
        scan.cancel()
        try await scan.value
        for _ in 0..<200 where retained != nil { try await Task.sleep(nanoseconds: 10_000_000) }
        XCTAssertNil(retained)
        withExtendedLifetime(stream) {}

        let missing = UUID().uuidString.withCString { name in
            var raw = allblue_hid_info_t()
            raw.id = name
            raw.path = name
            return ALLBlueHidInfo(raw)!
        }
        do {
            let device = try await ALLBlueHidDevice.open(missing)
            device.close()
            XCTFail("Opened a missing HID device")
        } catch let error as ALLBlueHidError {
            XCTAssertFalse(error.message.isEmpty)
        }
    }
}
#endif
