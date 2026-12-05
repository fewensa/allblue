import CALLBlue
import Foundation

public enum WifiBand: UInt8, Sendable { case unknown, band2Ghz, band5Ghz, band6Ghz }
public enum WifiSecurity: Int32, Sendable { case open, wpa2Personal, wpa3Personal, unsupported = 3 }
public enum SsidMatch: Sendable { case exact(String), prefix(String) }
public struct WifiAccessPoint: Sendable {
    public let ssid: String
    public let security: WifiSecurity
    public let bssid: String?
    public let rssiDbm: Int16?
    public let frequencyMhz: UInt32?
    public let seenTimestampMs: UInt64?
    public let band: WifiBand
    init(_ raw: UnsafePointer<allblue_wifi_access_point_t>, security: WifiSecurity) {
        ssid = String(cString: raw.pointee.ssid)
        self.security = security
        let radio = allblue_wifi_access_point_radio(raw)?.pointee
        bssid = radio?.bssid.map(String.init(cString:))
        rssiDbm = radio.flatMap { $0.has_rssi == 0 ? nil : $0.rssi_dbm }
        frequencyMhz = radio.flatMap { $0.frequency_mhz == 0 ? nil : $0.frequency_mhz }
        seenTimestampMs = radio.flatMap { $0.has_timestamp == 0 ? nil : $0.seen_timestamp_ms }
        band = radio.flatMap { WifiBand(rawValue: $0.band) } ?? .unknown
    }
}
public struct WifiHotspotConfig: Sendable {
    public var ssid: SsidMatch
    public var passphrase: String?
    public var security: WifiSecurity
    public var joinOnce: Bool
    public var timeout: TimeInterval
    public init(ssid: SsidMatch, passphrase: String? = nil, security: WifiSecurity = .open,
                joinOnce: Bool = true, timeout: TimeInterval = 0) {
        self.ssid = ssid
        self.passphrase = passphrase
        self.security = security
        self.joinOnce = joinOnce
        self.timeout = timeout
    }
}
extension WifiHotspotConfig {
    func native(_ strings: Strings) throws -> allblue_wifi_config_t {
        var raw = allblue_wifi_config_t()
        raw.struct_size = UInt32(MemoryLayout.size(ofValue: raw))
        switch ssid {
        case .exact(let ssid): raw.ssid = try strings.copy(ssid)
        case .prefix(let ssid): raw.ssid = try strings.copy(ssid); raw.match_prefix = 1
        }
        raw.passphrase = try strings.copy(passphrase)
        raw.security = security.rawValue
        raw.persistent = joinOnce ? 0 : 1
        raw.timeout_ms = try milliseconds(timeout)
        return raw
    }
}
public struct WifiHotspotInfo: Sendable {
    public let ssid: String
    public let prefixLength: UInt8
    public let gatewayIp: String?
    public let binding: NetworkBinding

    public let bssid: String?
    public let rssiDbm: Int16?
    public let frequencyMhz: UInt32?
    public let seenTimestampMs: UInt64?
    public let band: WifiBand

    init(_ pointer: UnsafePointer<allblue_wifi_info_t>) {
        let raw = pointer.pointee
        let radio = allblue_wifi_info_radio(pointer)?.pointee
        bssid = radio?.bssid.map(String.init(cString:))
        rssiDbm = radio.flatMap { $0.has_rssi == 0 ? nil : $0.rssi_dbm }
        frequencyMhz = radio.flatMap { $0.frequency_mhz == 0 ? nil : $0.frequency_mhz }
        seenTimestampMs = radio.flatMap { $0.has_timestamp == 0 ? nil : $0.seen_timestamp_ms }
        band = radio.flatMap { WifiBand(rawValue: $0.band) } ?? .unknown
        ssid = String(cString: raw.ssid)
        prefixLength = raw.prefix_len
        gatewayIp = raw.gateway_ip.map(String.init(cString:))
        binding = NetworkBinding(raw.bind)
    }
}

public final class WifiHotspotSession: @unchecked Sendable {
    public let info: WifiHotspotInfo
    private let lock = NSLock()
    private var pointer: OpaquePointer?
    fileprivate init(_ pointer: OpaquePointer, info: WifiHotspotInfo) {
        self.pointer = pointer
        self.info = info
    }
    /// Emits a new observation, then changes, until cancelled, closed or lost.
    public func watchState() -> AsyncThrowingStream<WifiHotspotState, Error> {
        do {
            let handle = try lock.whileLocked { () throws -> WifiHotspotStateHandle? in
                guard let pointer else { return nil }
                return try WifiHotspotStateHandle(session: pointer)
            }
            return AsyncThrowingStream(unfolding: { try await handle?.next() })
        } catch {
            return AsyncThrowingStream { $0.finish(throwing: error) }
        }
    }

    public func close() throws {
        try lock.whileLocked {
            guard let pointer else { return }
            self.pointer = nil
            try check(allblue_wifi_session_close(pointer))
        }
    }
    deinit { try? close() }
}

private func captureInfo(_ raw: UnsafePointer<allblue_wifi_info_t>?, _ context: UnsafeMutableRawPointer?) {
    guard let raw, let context else { return }
    context.assumingMemoryBound(to: WifiHotspotInfo?.self).pointee = WifiHotspotInfo(raw)
}

/// A one-shot cancellation token. Native connect and cancel may borrow it concurrently.
public final class WifiConnectCancellation: @unchecked Sendable {
    fileprivate let pointer = allblue_wifi_cancellation_new()
    public init() {}
    private let lock = NSLock()
    private var cancelled = false
    fileprivate var isCancelled: Bool { lock.whileLocked { cancelled } }
    public func cancelConnect() {
        lock.whileLocked { cancelled = true }
        allblue_wifi_cancel(pointer)
    }
    deinit { allblue_wifi_cancellation_free(pointer) }
}

public enum WifiHotspot {
    public static func scanAccessPoints(timeout: TimeInterval) async throws -> [WifiAccessPoint] {
        try await offload {
            var points: [WifiAccessPoint] = []
            try withUnsafeMutablePointer(to: &points) { context in
                try check(allblue_wifi_scan(try milliseconds(timeout), { raw, context in
                    guard let raw, let context else { return }
                    let security = WifiSecurity(rawValue: raw.pointee.security) ?? .unsupported
                    context.assumingMemoryBound(to: [WifiAccessPoint].self).pointee.append(
                        WifiAccessPoint(raw, security: security))
                }, context))
            }
            return points
        }
    }
    public static func currentNetwork() async throws -> WifiHotspotInfo? {
        try await offload {
            var info: WifiHotspotInfo?
            try withUnsafeMutablePointer(to: &info) { try check(allblue_wifi_current(captureInfo, $0)) }
            return info
        }
    }
    public static func connect(_ config: WifiHotspotConfig, cancellation: WifiConnectCancellation = .init())
        async throws -> WifiHotspotSession {
        try await withTaskCancellationHandler {
            try await associate(config, cancellation)
        } onCancel: { cancellation.cancelConnect() }
    }

    private static func associate(_ config: WifiHotspotConfig, _ cancellation: WifiConnectCancellation)
        async throws -> WifiHotspotSession {
        try await offload {
            if cancellation.isCancelled { throw ALLBlueError.cancelled }
            guard config.security != .unsupported else {
                throw ALLBlueError(code: .unsupported, message: "Unsupported Wi-Fi security")
            }
            let strings = Strings()
            defer { withExtendedLifetime(strings) {} }
            var raw = try config.native(strings)
            defer { withExtendedLifetime(cancellation) {} }
            raw.cancellation = cancellation.pointer
            var pointer: OpaquePointer?
            var info: WifiHotspotInfo?
            do {
                try withUnsafeMutablePointer(to: &info) { try check(allblue_wifi_connect(&raw, captureInfo, $0, &pointer)) }
            } catch let error as ALLBlueError where error.code == .disconnected && cancellation.isCancelled {
                // Older native libraries report a cancelled join as disconnected.
                throw ALLBlueError(code: .cancelled, message: error.message)
            }
            guard let pointer, let info else {
                _ = allblue_wifi_session_close(pointer)
                throw ALLBlueError(code: .internalError, message: "Missing hotspot session information")
            }
            return WifiHotspotSession(pointer, info: info)
        }
    }
}
