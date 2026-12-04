import Foundation
import XCTest
@testable import ALLBlue

private actor PromptReceipt {
    var seen = false
    func record() { seen = true }
}

final class PairingTests: XCTestCase {
    @MainActor
    func testPairingFixture() async throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["ALLBLUE_PAIRING_FIXTURE"] == "1")
        let cases: [(String, PairingPrompt.Kind?, PairingReply, AccessStatus)] = [
            ("00:11:22:33:44:55", .confirm, .accept, .ready),
            ("00:11:22:33:44:66", .requestPin, .pin("1234"), .ready),
            ("00:11:22:33:44:67", .displayPin, .accept, .ready),
            ("00:11:22:33:44:68", nil, .reject, .ready),
            ("00:11:22:33:44:69", nil, .reject, .unsupported),
            ("00:11:22:33:44:55", .confirm, .reject, .denied),
            ("00:11:22:33:44:55", .confirm, .cancel, .cancelled)
        ]
        for (id, kind, reply, status) in cases {
            let request = AccessRequest.pair(.classic(deviceId: id), handler: { prompt in
                guard prompt.deviceId == id, prompt.kind == kind,
                      prompt.passkey == (kind == .confirm ? 321456 : nil),
                      kind != .displayPin || prompt.displayPin == "0042" else {
                    throw ALLBlueError.invalid("Unexpected fixture prompt")
                }
                return reply
            })
            let passive = try await ALLBlue.accessStatus(request)
            XCTAssertEqual(passive.status, .pairingNeeded)
            let result = try await ALLBlue.requestAccess(request, timeout: 1)
            XCTAssertEqual(result.status, status)
            if status == .ready {
                guard case .classic(let target, _, _, _, _, _, _, _)? = result.endpoint else {
                    return XCTFail("Missing paired Classic target")
                }
                XCTAssertEqual(target, id)
                if id == "00:11:22:33:44:55", ProcessInfo.processInfo.environment["ALLBLUE_PAIRING_PEER_CASES"] == "1",
                   let endpoint = result.endpoint {
                    let channel = try await ALLBlue.open(endpoint, interactive: false)
                    defer { channel.close() }
                    try await channel.write(Data([0x43]))
                    let echo = try await channel.readExact(length: 1)
                    XCTAssertEqual(echo, Data([0x43]))
                }
            } else {
                XCTAssertNil(result.endpoint)
            }
        }
    }

    @MainActor
    func testPairingTimeoutDoesNotWaitForLateHandler() async throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["ALLBLUE_PAIRING_FIXTURE"] == "1")
        let seen = PromptReceipt()
        let request = AccessRequest.pair(.classic(deviceId: "00:11:22:33:44:55"), handler: { _ in
            await seen.record()
            await withCheckedContinuation { wait in
                DispatchQueue.global().asyncAfter(deadline: .now() + 0.6) { wait.resume() }
            }
            return .accept
        })
        let outcome = try await ALLBlue.requestAccess(request, timeout: 0.25)
        let received = await seen.seen
        XCTAssertTrue(received)
        XCTAssertEqual(outcome.status, .timeout)
        XCTAssertNil(outcome.endpoint)
    }

    @MainActor
    func testPairingTaskCancellation() async throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["ALLBLUE_PAIRING_FIXTURE"] == "1")
        let request = AccessRequest.pair(.classic(deviceId: "00:11:22:33:44:55"), handler: { _ in
            try await Task.sleep(nanoseconds: 5_000_000_000)
            return .accept
        })
        let pairing = Task { try await ALLBlue.requestAccess(request, timeout: 2) }
        try await Task.sleep(nanoseconds: 100_000_000)
        pairing.cancel()
        do {
            _ = try await pairing.value
            XCTFail("Expected task cancellation")
        } catch is CancellationError {}
    }
}
