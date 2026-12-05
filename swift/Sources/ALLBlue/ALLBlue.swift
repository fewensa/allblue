import CALLBlue
import Foundation

public enum ALLBlue {
    /// Concrete transports available in the linked native library.
    public static var supportedTransports: Set<Transport> {
        let mask = allblue_supported_transports()
        return Set(Transport.allCases.filter { $0 != .all && mask & (1 << $0.rawValue) != 0 })
    }

    public static func supportsTransport(_ transport: Transport) -> Bool {
        let available = supportedTransports
        return transport == .all ? !available.isEmpty : available.contains(transport)
    }

    public static func open(_ endpoint: ALLBlueEndpoint, retry: OpenRetry? = nil,
                            interactive: Bool = false) async throws -> ALLBlueChannel {
        try Task.checkCancellation()
        let control = try OpenControl(retry)
        return try await withTaskCancellationHandler {
            try await offload {
                try endpoint.open { kind, typed, channel in control.open(kind, typed, interactive, &channel) }
            }
        } onCancel: { control.cancel() }
    }

    public static func open(_ endpoint: TcpEndpoint, retry: OpenRetry? = nil,
                            interactive: Bool = false) async throws -> ALLBlueChannel {
        try await open(.tcp(endpoint), retry: retry, interactive: interactive)
    }

    public static func open(_ endpoint: UdpEndpoint, retry: OpenRetry? = nil,
                            interactive: Bool = false) async throws -> ALLBlueChannel {
        try await open(.udp(endpoint), retry: retry, interactive: interactive)
    }

    public static func discover(_ options: NetDiscoveryOptions, filter: (@Sendable (ALLBlueDevice) -> Bool)? = nil)
        -> AsyncThrowingStream<ALLBlueDevice, Error> {
        discover(options, interactive: false, filter: filter)
    }

    public static func discover(_ options: NetDiscoveryOptions, interactive: Bool,
                                filter: (@Sendable (ALLBlueDevice) -> Bool)? = nil)
        -> AsyncThrowingStream<ALLBlueDevice, Error> {
        discovery(filter, filterInBackend: true) {
            try options.start($0, &$1, filtering: filter != nil, interactive: interactive)
        }
    }

    public static func devices(transport: Transport = .all, filter: (@Sendable (ALLBlueDevice) -> Bool)? = nil)
        async throws -> [ALLBlueDevice] {
        try await offload { try snapshot(transport, filter) }
    }

    public static func discover(transport: Transport = .all, filter: (@Sendable (ALLBlueDevice) -> Bool)? = nil)
        -> AsyncThrowingStream<ALLBlueDevice, Error> {
        discovery(transport, filter)
    }

    public static func discover(transport: Transport = .all, interactive: Bool,
                                filter: (@Sendable (ALLBlueDevice) -> Bool)? = nil)
        -> AsyncThrowingStream<ALLBlueDevice, Error> {
        discovery(transport, filter, interactive: interactive)
    }
}
