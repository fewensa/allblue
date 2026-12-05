import CALLBlue

public enum WifiHotspotState: Int32, Sendable {
    case connected = 0, unknown = 1, lost = 2
}

final class WifiHotspotStateHandle: @unchecked Sendable {
    private let pointer: OpaquePointer

    init(session: OpaquePointer) throws {
        var handle: OpaquePointer?
        try check(allblue_wifi_session_watch_state(session, &handle))
        pointer = handle!
    }

    deinit { allblue_wifi_state_free(pointer) }

    func next() async throws -> WifiHotspotState? {
        try await withTaskCancellationHandler {
            try await offload {
                var state: Int32 = -1
                try check(allblue_wifi_state_next(self.pointer, .max, &state))
                return WifiHotspotState(rawValue: state)
            }
        } onCancel: {
            allblue_wifi_state_cancel(self.pointer)
        }
    }
}
