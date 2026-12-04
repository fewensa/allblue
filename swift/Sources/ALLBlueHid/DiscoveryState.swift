import CALLBlueHid
import Foundation

private final class DiscoveryStateHandle: @unchecked Sendable {
    let pointer: OpaquePointer

    init() throws {
        var handle: OpaquePointer?
        try check(allblue_hid_watch_discovery_state(&handle))
        pointer = handle!
    }

    deinit { allblue_hid_discovery_state_free(pointer) }

    func next() async throws -> Bool? {
        try await withTaskCancellationHandler {
            try await offload {
                var state: Int32 = -1
                try check(allblue_hid_discovery_state_next(self.pointer, 1, &state))
                return state < 0 ? nil : state != 0
            }
        } onCancel: {
            allblue_hid_discovery_state_stop(self.pointer)
        }
    }
}

extension ALLBlueHidDevice {
    public static func isDiscovering() throws -> Bool {
        var state: UInt8 = 0
        try check(allblue_hid_is_discovering(&state))
        return state != 0
    }

    /// Yields the current discovery state first, including transitions queued before the first read.
    public static func watchDiscoveryState() -> AsyncThrowingStream<Bool, Error> {
        do {
            let handle = try DiscoveryStateHandle()
            return AsyncThrowingStream(unfolding: { try await handle.next() })
        } catch {
            return AsyncThrowingStream { $0.finish(throwing: error) }
        }
    }
}
