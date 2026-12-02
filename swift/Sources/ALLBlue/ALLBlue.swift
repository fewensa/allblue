import Foundation

public enum ALLBlue {
    public static func open(_ endpoint: ALLBlueEndpoint) async throws -> ALLBlueChannel {
        try await offload { try endpoint.open() }
    }

    public static func open(_ endpoint: TcpEndpoint) async throws -> ALLBlueChannel { try await open(.tcp(endpoint)) }
    public static func open(_ endpoint: UdpEndpoint) async throws -> ALLBlueChannel { try await open(.udp(endpoint)) }

    public static func discover(_ options: NetDiscoveryOptions) -> AsyncThrowingStream<ALLBlueDevice, Error> {
        discovery(nil) { try options.start($0, &$1) }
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
