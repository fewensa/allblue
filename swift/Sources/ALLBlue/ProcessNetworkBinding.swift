import CALLBlue
import Foundation

/// Lease for the process default used by new unbound sockets and DNS.
public final class ProcessNetworkBinding: @unchecked Sendable {
    private let lock = NSLock()
    private var pointer: OpaquePointer?

    private init(_ pointer: OpaquePointer?) throws {
        guard let pointer else {
            throw ALLBlueError(code: .internalError, message: "Missing process network lease")
        }
        self.pointer = pointer
    }

    public static func acquire(binding: NetworkBinding) async throws -> ProcessNetworkBinding {
        try await offload {
            var pointer: OpaquePointer?
            try Strings().withBinding(binding) { try check(allblue_process_network_acquire($0, &pointer)) }
            return try ProcessNetworkBinding(pointer)
        }
    }

    public static func acquire(wifi: WifiHotspotConfig, interactive: Bool = false) async throws -> ProcessNetworkBinding {
        try await offload {
            var pointer: OpaquePointer?
            try Strings().withWifi(wifi) {
                try check(allblue_process_network_acquire_wifi($0, interactive ? 1 : 0, &pointer))
            }
            return try ProcessNetworkBinding(pointer)
        }
    }

    /// A failed restoration leaves the lease available for a retry.
    public func close() throws {
        try lock.whileLocked {
            guard let pointer else { return }
            try check(allblue_process_network_release(pointer))
            self.pointer = nil
        }
    }

    deinit { if let pointer { allblue_process_network_free(pointer) } }
}
