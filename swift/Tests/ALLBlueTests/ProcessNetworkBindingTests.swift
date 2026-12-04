import XCTest
@testable import ALLBlue

final class ProcessNetworkBindingTests: XCTestCase {
    func testHostReportsUnsupported() async throws {
        do {
            let lease = try await ProcessNetworkBinding.acquire(binding: .init(networkHandle: 42))
            try lease.close()
            XCTFail("Expected unsupported process routing")
        } catch let error as ALLBlueError {
            XCTAssertEqual(error.code, .unsupported)
        }
        do {
            let lease = try await ProcessNetworkBinding.acquire(wifi: .init(ssid: .exact("Station")), interactive: true)
            try lease.close()
            XCTFail("Expected unsupported process routing")
        } catch let error as ALLBlueError {
            XCTAssertEqual(error.code, .unsupported)
        }
    }
}
