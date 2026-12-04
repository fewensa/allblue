import XCTest
import ALLBlueHid

final class DiscoveryStateTests: XCTestCase {
    func testInitialAndWaitingReaderCancellation() async throws {
        #if os(iOS)
        XCTAssertThrowsError(try ALLBlueHidDevice.isDiscovering()) {
            XCTAssertEqual(($0 as? ALLBlueHidError)?.code, .unsupported)
        }
        #else
        let stream = ALLBlueHidDevice.watchDiscoveryState()
        var initial = stream.makeAsyncIterator()
        let current = try await initial.next()
        XCTAssertEqual(current, false)
        XCTAssertFalse(try ALLBlueHidDevice.isDiscovering())
        let scan = Task {
            for try await _ in ALLBlueHidDevice.discover(filter: { _ in false }) {}
        }
        defer { scan.cancel() }
        let started = try await initial.next()
        XCTAssertEqual(started, true)
        scan.cancel()
        _ = await scan.result
        let stopped = try await initial.next()
        XCTAssertEqual(stopped, false)
        let reader = Task {
            var next = stream.makeAsyncIterator()
            return try await next.next()
        }
        reader.cancel()
        do {
            let end = try await reader.value
            XCTAssertNil(end)
        } catch is CancellationError {}
        #endif
    }
}
