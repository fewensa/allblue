import CALLBlue
import Foundation

/// Inbound callbacks for a single custom attachment.
public final class DriverSink: @unchecked Sendable {
    private let lock = NSLock()
    private var pointer: UnsafeMutablePointer<allblue_custom_sink_t>?
    private var active = 0
    private var detached = false

    init(_ pointer: UnsafeMutablePointer<allblue_custom_sink_t>) { self.pointer = pointer }

    public func push(_ data: Data) {
        withSink { sink in
            data.withUnsafeBytes { bytes in
                allblue_custom_sink_push_data(sink, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count)
            }
        }
    }

    public func pushFlowControl(_ data: Data) {
        withSink { sink in
            data.withUnsafeBytes { bytes in
                allblue_custom_sink_push_flow_control(sink, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count)
            }
        }
    }

    public func notifyWriteReady() {
        withSink { allblue_custom_sink_notify_write_ready($0) }
    }

    public func disconnect(_ kind: DisconnectReason.Kind) throws {
        var result: allblue_status_t?
        withSink { result = allblue_custom_sink_disconnect($0, kind.rawValue) }
        guard let result else { throw ALLBlueError.disconnected }
        try check(result)
    }

    @discardableResult
    private func withSink(_ fn: (UnsafeMutablePointer<allblue_custom_sink_t>) -> Void) -> Bool {
        let current = lock.whileLocked { () -> UnsafeMutablePointer<allblue_custom_sink_t>? in
            guard !detached, let pointer else { return nil }
            active += 1
            return pointer
        }
        guard let current else { return false }
        defer {
            let released = lock.whileLocked {
                active -= 1
                return takeIdleSink()
            }
            if let released { allblue_custom_sink_free(released) }
        }
        fn(current)
        return true
    }

    func detach() {
        let released = lock.whileLocked {
            detached = true
            return takeIdleSink()
        }
        if let released { allblue_custom_sink_free(released) }
    }

    // Called with the lock held. An inbound callback may close its own channel.
    private func takeIdleSink() -> UnsafeMutablePointer<allblue_custom_sink_t>? {
        guard detached, active == 0 else { return nil }
        defer { pointer = nil }
        return pointer
    }
}

/// Valid during its driver's writePacket call.
public final class DriverWriteControl: @unchecked Sendable {
    private let lock = NSRecursiveLock()
    private var pointer: UnsafePointer<allblue_custom_write_t>?

    init(_ pointer: UnsafePointer<allblue_custom_write_t>?) { self.pointer = pointer }

    public var isCancelled: Bool {
        lock.lock()
        defer { lock.unlock() }
        guard let scope = pointer?.pointee else { return true }
        return (scope.is_cancelled?(scope.context) ?? 0) != 0
    }

    public func submitted() {
        lock.lock()
        defer { lock.unlock() }
        guard let scope = pointer?.pointee else { return }
        scope.submitted?(scope.context)
    }

    func expire() {
        lock.lock()
        pointer = nil
        lock.unlock()
    }
}
