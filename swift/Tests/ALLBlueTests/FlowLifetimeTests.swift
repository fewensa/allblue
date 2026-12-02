@preconcurrency import Dispatch
import Foundation
import XCTest
@testable import ALLBlue

final class FlowLifetimeTests: XCTestCase, @unchecked Sendable {
    func testClearingParserDrainsActiveCallback() async throws {
        let driver = Loopback()
        let channel = try driver.open()
        defer { channel.close() }
        let entered = DispatchSemaphore(value: 0)
        let resume = DispatchSemaphore(value: 0)
        let clearing = DispatchSemaphore(value: 0)
        let cleared = DispatchSemaphore(value: 0)
        try channel.setCustomFlow(.init { _ in
            entered.signal()
            _ = resume.wait(timeout: .now() + 5)
            return FlowDecision()
        })
        let push = Task { try await offload { driver.credit([1]) } }
        let started = try await offload { entered.wait(timeout: .now() + 2) == .success }
        XCTAssertTrue(started)
        let clear = Task {
            try await offload {
                clearing.signal()
                try channel.setCustomFlow(nil)
                cleared.signal()
            }
        }
        let waiting = try await offload {
            clearing.wait(timeout: .now() + 2) == .success && cleared.wait(timeout: .now() + 0.05) == .timedOut
        }
        resume.signal()
        XCTAssertTrue(waiting)
        try await push.value
        try await clear.value
    }

    func testParserCanReplaceItself() async throws {
        let driver = Loopback()
        let channel = try driver.open()
        defer { channel.close() }
        try channel.setCustomFlow(.init { [weak channel] _ in
            do {
                try channel?.setCustomFlow(.init(initialCredits: 1) { _ in FlowDecision() })
            } catch { XCTFail("Reentrant flow replacement failed") }
            return FlowDecision()
        })
        driver.credit([9])
        try await channel.write(Data([7]), mode: .customFlow)
        XCTAssertEqual(try channel.tryRead(), Data([7]))
        try channel.setCustomFlow(nil)
    }
}
