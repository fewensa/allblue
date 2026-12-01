import Foundation

public enum ALLBlue {
    public static func open(_ endpoint: ALLBlueEndpoint) async throws -> ALLBlueChannel {
        try await offload { try endpoint.open() }
    }

    public static func devices(transport: Transport = .all, filter: (@Sendable (ALLBlueDevice) -> Bool)? = nil)
        async throws -> [ALLBlueDevice] {
        try await offload { try snapshot(transport, filter) }
    }

    public static func discover(transport: Transport = .all, filter: (@Sendable (ALLBlueDevice) -> Bool)? = nil)
        -> AsyncThrowingStream<ALLBlueDevice, Error> {
        discovery(transport, filter)
    }
}
