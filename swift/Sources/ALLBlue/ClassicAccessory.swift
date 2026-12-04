import CALLBlue
import Foundation

public struct AccessoryEvent: Sendable {
    public let attached: Bool
    public let device: ALLBlueDevice
}

public enum ALLBlueClassic {
    /// Show the iOS picker. Refresh Classic devices and select by connection ID after success.
    public static func showAccessoryPicker(timeout: TimeInterval = 60) async throws {
        let duration = try milliseconds(timeout)
        try await offload { try check(allblue_classic_show_accessory_picker(duration)) }
    }

    /// Observe subsequent events. Query Classic devices for the initial snapshot.
    public static func watchAccessories() throws -> AccessoryWatcher {
        try AccessoryWatcher()
    }
}

public final class AccessoryWatcher: AsyncSequence, @unchecked Sendable {
    public typealias Element = AccessoryEvent
    private let pointer: OpaquePointer

    fileprivate init() throws {
        var handle: OpaquePointer?
        try check(allblue_classic_watch_accessories(&handle))
        guard let handle else {
            throw ALLBlueError(code: .internalError, message: "Native accessory watcher is missing")
        }
        pointer = handle
    }

    deinit {
        allblue_classic_accessory_stop(pointer)
        allblue_classic_accessory_free(pointer)
    }

    /// Unregister and wake any outstanding read.
    public func stop() { allblue_classic_accessory_stop(pointer) }

    public func makeAsyncIterator() -> Iterator { Iterator(watcher: self) }

    public struct Iterator: AsyncIteratorProtocol {
        fileprivate let watcher: AccessoryWatcher

        public mutating func next() async throws -> AccessoryEvent? {
            try await watcher.nextEvent()
        }
    }

    private func nextEvent() async throws -> AccessoryEvent? {
        try await withTaskCancellationHandler {
            try await offload {
                var attached: UInt8 = 0
                var raw: UnsafeMutablePointer<allblue_device_t>?
                try check(allblue_classic_accessory_next(self.pointer, 1, &attached, &raw))
                guard let raw else { return nil }
                defer { allblue_devices_free(raw, 1) }
                guard let device = ALLBlueDevice(raw.pointee) else {
                    throw ALLBlueError(code: .internalError, message: "Invalid native accessory")
                }
                return AccessoryEvent(attached: attached != 0, device: device)
            }
        } onCancel: {
            self.stop()
        }
    }
}
