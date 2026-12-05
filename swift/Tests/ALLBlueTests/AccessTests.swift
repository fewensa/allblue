import XCTest
@testable import ALLBlue

final class AccessTests: XCTestCase {
    func testSupportedTransports() {
        let available = ALLBlue.supportedTransports
        XCTAssertTrue(available.contains(.net))
        XCTAssertFalse(available.contains(.all))
        XCTAssertEqual(ALLBlue.supportsTransport(.all), !available.isEmpty)
        for transport in Transport.allCases where transport != .all {
            XCTAssertEqual(ALLBlue.supportsTransport(transport), available.contains(transport))
        }
    }

    #if os(iOS)
    @MainActor
    func testUnsupportedUSBMessage() async throws {
        XCTAssertFalse(ALLBlue.supportsTransport(.usb))
        let result = try await ALLBlue.accessStatus(.discover(.usb))
        XCTAssertEqual(result.status, .unsupported)
        XCTAssertEqual(result.message, "Transport 'usb' is not supported on iOS.")
    }
    #endif
    #if os(macOS)
    @MainActor
    func testLocalNetworkInCommandLineHost() async throws {
        let passive = try await ALLBlue.accessStatus(.localNetwork)
        let requested = try await ALLBlue.requestAccess(.localNetwork)
        for result in [passive, requested] {
            XCTAssertEqual(result.status, .unsupported)
            XCTAssertNil(result.endpoint)
        }
    }
    #endif

    @MainActor
    func testReadinessAndExactEndpoint() async throws {
        let endpoint = TcpEndpoint(host: "127.0.0.1", port: 9)
        let request = AccessRequest.open(.tcp(endpoint))
        let status = try await ALLBlue.accessStatus(request)
        let prepared = try await ALLBlue.requestAccess(request, timeout: 1)
        for outcome in [status, prepared] {
            XCTAssertEqual(outcome.status, .ready)
            guard case .tcp(let target) = outcome.endpoint else {
                return XCTFail("Missing resolved TCP endpoint")
            }
            XCTAssertEqual(target.host, endpoint.host)
            XCTAssertEqual(target.port, endpoint.port)
        }
        let selection = try await ALLBlue.requestAccess(.select(.tcp(endpoint)))
        XCTAssertEqual(selection.status, .unsupported)
        XCTAssertNil(selection.endpoint)
    }

    @MainActor
    func testCancelledTask() async throws {
        let request = AccessRequest.discover(.net)
        let task = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return try await ALLBlue.requestAccess(request)
        }
        do {
            _ = try await task.value
            XCTFail("Expected cancellation")
        } catch is CancellationError {}
    }
}
