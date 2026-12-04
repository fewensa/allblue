import CALLBlue
import Foundation

private final class DiscoveryStateHandle: @unchecked Sendable {
    let pointer: OpaquePointer

    init(_ transport: Transport) throws {
        var handle: OpaquePointer?
        try check(allblue_watch_discovery_state(transport.rawValue, &handle))
        pointer = handle!
    }

    deinit { allblue_discovery_state_free(pointer) }

    func next() async throws -> Bool? {
        try await withTaskCancellationHandler {
            try await offload {
                var state: Int32 = -1
                try check(allblue_discovery_state_next(self.pointer, 1, &state))
                return state < 0 ? nil : state != 0
            }
        } onCancel: {
            allblue_discovery_state_stop(self.pointer)
        }
    }
}

extension ALLBlue {
    public static func isDiscovering(transport: Transport = .all) throws -> Bool {
        var state: UInt8 = 0
        try check(allblue_is_discovering(transport.rawValue, &state))
        return state != 0
    }

    /// Yields the current discovery state first, including transitions queued before the first read.
    public static func watchDiscoveryState(transport: Transport = .all) -> AsyncThrowingStream<Bool, Error> {
        do {
            let handle = try DiscoveryStateHandle(transport)
            return AsyncThrowingStream(unfolding: { try await handle.next() })
        } catch {
            return AsyncThrowingStream { $0.finish(throwing: error) }
        }
    }
}
