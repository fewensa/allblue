#if os(Linux) || os(macOS)
import Foundation
import XCTest
@testable import ALLBlue
#if os(Linux)
import Glibc
#else
import Darwin
#endif

final class SerialTests: XCTestCase, @unchecked Sendable {
    func testPseudoTerminal() async throws {
        var master: Int32 = -1
        var slave: Int32 = -1
        var path = [CChar](repeating: 0, count: 1024)
        XCTAssertEqual(openpty(&master, &slave, &path, nil, nil), 0)
        guard master >= 0, slave >= 0 else { return }
        defer { _ = close(master) }
        let name = path.withUnsafeBufferPointer { String(cString: $0.baseAddress!) }
        _ = close(slave)
        let channel = try await ALLBlue.open(.serial(path: name))
        defer { channel.close() }
        let bytes: [UInt8] = [0, 13, 255]
        XCTAssertEqual(write(master, bytes, bytes.count), bytes.count)
        let reply = try await channel.readExact(length: 3)
        XCTAssertEqual(reply, Data(bytes))
        try await channel.write(Data(bytes))
        var event = pollfd(fd: master, events: Int16(POLLIN), revents: 0)
        guard poll(&event, 1, 2000) == 1 else { return XCTFail("No serial output") }
        var result = [UInt8](repeating: 0, count: 3)
        XCTAssertEqual(read(master, &result, 3), 3)
        XCTAssertEqual(result, bytes)
    }

    func testSnapshotAndScanCancellation() async throws {
        final class Token: Sendable {}
        let snapshot = try await ALLBlue.devices(transport: .serial) { _ in false }
        XCTAssertTrue(snapshot.isEmpty)
        var token: Token? = Token()
        weak var weakToken = token
        let stream = ALLBlue.discover(transport: .serial) { [token] _ in token == nil }
        token = nil
        let scan = Task { for try await _ in stream {} }
        scan.cancel()
        try await scan.value
        // The native callback retains the predicate until discover_stop drains.
        for _ in 0..<200 where weakToken != nil { try await Task.sleep(nanoseconds: 10_000_000) }
        XCTAssertNil(weakToken)
        withExtendedLifetime(stream) {}
    }
}
#endif
