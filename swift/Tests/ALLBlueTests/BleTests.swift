import CALLBlue
import Foundation
import XCTest
@testable import ALLBlue

final class BleTests: XCTestCase, @unchecked Sendable {
    func testPaddedSerialDeviceTextStopsAtTheFirstNul() throws {
        try "/dev/example".withCString { path in
            try "Printer\0padding".withCString { name in
                try "Serial\0\0".withCString { serial in
                    var raw = allblue_device_t()
                    raw.transport = Transport.serial.rawValue
                    raw.id = path
                    raw.path = path
                    raw.name = name
                    raw.serial_number = serial
                    let device = try XCTUnwrap(ALLBlueDevice(raw))
                    XCTAssertEqual(device.name, "Printer")
                    guard case let .serial(detail) = device.detail else {
                        return XCTFail("Missing serial details")
                    }
                    XCTAssertEqual(detail.path, "/dev/example")
                    XCTAssertEqual(detail.serialNumber, "Serial")
                }
            }
        }
    }

    func testOptionsAndScopedSelectors() {
        let endpoint = ALLBlueEndpoint.ble(deviceId: "id", preferredMtu: 247, writeStallTimeout: 3,
            ivtFallbackOnCreditTimeout: true,
            profileCandidates: [.init(service: .prefix("0000ff00"), write: .pattern("0000ff02-*"))],
            interChunkDelay: 0.008)
        XCTAssertThrowsError(try endpoint.open { kind, ptr, _ in
            XCTAssertEqual(kind, .ble)
            let opts = ptr.assumingMemoryBound(to: allblue_ble_open_opts_t.self).pointee
            guard let candidate = opts.profile_candidates?.pointee else {
                XCTFail("Missing native options")
                return ALLBLUE_ERR_INVALID_ARG
            }
            XCTAssertEqual(opts.preferred_mtu, 247)
            XCTAssertEqual(opts.write_stall_timeout_ms, 3000)
            XCTAssertEqual(opts.ivt_fallback_on_credit_timeout, 1)
            XCTAssertEqual(opts.inter_chunk_delay_ms, 8)
            XCTAssertEqual(opts.profile_candidate_count, 1)
            XCTAssertEqual(candidate.service.kind, 1)
            XCTAssertEqual(String(cString: candidate.service.value), "0000ff00")
            XCTAssertEqual(candidate.write.kind, 2)
            XCTAssertNil(candidate.notify.value)
            return ALLBLUE_ERR_UNSUPPORTED
        })
    }

    func testPublicBleConsumer() async throws {
        guard let id = ProcessInfo.processInfo.environment["ALLBLUE_FIXTURE_BLE_ID"] else {
            throw XCTSkip("Requires private ble_sdk_fixture")
        }
        let state = try await ALLBlueBle.adapterState()
        XCTAssertEqual(state, .on)
        var states = ALLBlueBle.watchAdapterState().makeAsyncIterator()
        let initial = try await states.next()
        XCTAssertEqual(initial, state)
        let devices = try await ALLBlue.devices(transport: .ble)
        XCTAssertEqual(devices.map(\.id), [id])
        guard case let .ble(ad) = devices.first?.detail else { return XCTFail("Missing BLE advertisement") }
        XCTAssertEqual(ad.localName, "Broadcast name")
        XCTAssertEqual(ad.address, id)
        XCTAssertEqual(ad.txPowerDbm, -12)
        XCTAssertEqual(ad.manufacturerRecords.map(\.companyId), [42])
        XCTAssertEqual(ad.manufacturerRecords.map(\.data), [Data([1, 2, 3])])
        XCTAssertEqual(ad.serviceData["180f"], Data([0, 100]))

        let endpoint = ALLBlueEndpoint.ble(deviceId: id, overrideChunkSize: 2, preferredMtu: 247,
            profileCandidates: [.init(service: .prefix("0000ff00"), write: .pattern("0000ff02-*"))],
            interChunkDelay: 0.008)
        let channel = try await ALLBlue.open(endpoint)
        defer { channel.close() }
        let ble = try XCTUnwrap(channel as? ALLBlueBleChannel)
        let profile = try await ble.profileInfo()
        XCTAssertTrue(profile.writeUuid.hasPrefix("0000ff02-"))
        XCTAssertFalse(profile.writeWithResponse)
        let status = try await ble.readCharacteristic("ff04", serviceUuid: "ff00", timeout: 1)
        XCTAssertEqual(status, Data([1, 2, 3]))
        let limits = try await ble.mtu()
        XCTAssertEqual(limits.effectivePayload, 2)
        var updates = ble.watchMtu().makeAsyncIterator()
        let observed = try await updates.next()
        XCTAssertEqual(observed, limits)
        try await ble.write(Data([0, 1, 2, 3, 4]))
    }

    func testIVTConfirmedSuffix() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let id = env["ALLBLUE_FIXTURE_BLE_ID"], let path = env["ALLBLUE_FIXTURE_BLE_PACKETS"] else {
            throw XCTSkip("Requires private ble_sdk_fixture")
        }
        func packets() throws -> [Substring] { try String(contentsOfFile: path, encoding: .utf8).split(separator: "\n") }
        for fallback in [false, true] {
            let channel = try await ALLBlue.open(.ble(deviceId: id, profile: .ivtFf00, writeMode: .ivtFf03,
                overrideChunkSize: 2, writeStallTimeout: 0.08, ivtFallbackOnCreditTimeout: fallback))
            defer { channel.close() }
            let start = try packets().count
            let payload = Data(0..<17)
            do {
                try await channel.write(payload)
                XCTAssertTrue(fallback)
            } catch let error as ALLBlueError {
                XCTAssertFalse(fallback)
                XCTAssertEqual(error.code, .timeout)
            }
            let expected = ["0001","0203","0405","0607","0809","0a0b","0c0d"] + (fallback ? ["0e0f","10"] : [])
            XCTAssertEqual(try packets().dropFirst(start).map(String.init), expected)
        }
    }
}
