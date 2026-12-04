import Foundation
import XCTest
@testable import ALLBlue

final class ClassicAccessoryTests: XCTestCase {
    @MainActor
    func testAccessoryHostCapability() async throws {
        if ProcessInfo.processInfo.environment["ALLBLUE_MFI_FIXTURE"] != nil {
            throw XCTSkip("Fixture models an ExternalAccessory host")
        }
        #if !os(iOS)
        do {
            try await ALLBlueClassic.showAccessoryPicker()
            XCTFail("Expected unsupported picker")
        } catch let error as ALLBlueError {
            XCTAssertEqual(error.code, .unsupported)
        }
        #endif
        #if !os(iOS) && !os(macOS)
        XCTAssertThrowsError(try ALLBlueClassic.watchAccessories()) {
            XCTAssertEqual(($0 as? ALLBlueError)?.code, .unsupported)
        }
        #endif
    }

    @MainActor
    func testAccessoryFixture() async throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["ALLBLUE_MFI_FIXTURE"] != nil)
        do {
            try await ALLBlueClassic.showAccessoryPicker()
            XCTFail("First fixture picker should cancel")
        } catch let error as ALLBlueError {
            XCTAssertEqual(error.code, .cancelled)
        }
        try await observeFixture()
        let reopened = try ALLBlueClassic.watchAccessories()
        reopened.stop()
    }

    private func observeFixture() async throws {
        let watcher = try ALLBlueClassic.watchAccessories()
        defer { watcher.stop() }
        var events = watcher.makeAsyncIterator()
        try await ALLBlueClassic.showAccessoryPicker()
        let attached = try await events.next()
        let removed = try await events.next()
        XCTAssertEqual(attached?.attached, true)
        XCTAssertEqual(removed?.attached, false)
        XCTAssertEqual(attached?.device.id, "73")
        XCTAssertEqual(removed?.device.id, "73")
        let devices = try await ALLBlue.devices(transport: .classic)
        let selected = try XCTUnwrap(devices.first { $0.id == "73" })
        let channel = try await ALLBlue.open(.classic(deviceId: selected.id, mfiProtocol: "com.example.meter"),
                                             interactive: false)
        defer { channel.close() }
        try await channel.write(Data([0x41]))
        let echo = try await channel.readExact(length: 1)
        XCTAssertEqual(echo, Data([0x41]))
    }
}
