import CALLBlue
import Foundation

public enum WifiSecurity: Int32, Sendable { case open, wpa2Personal, wpa3Personal }
public enum SsidMatch: Sendable { case exact(String), prefix(String) }
public struct WifiAccessPoint: Sendable {
    public let ssid: String
    public let security: WifiSecurity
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
public struct WifiHotspotInfo: Sendable {
    public let ssid: String
    public let prefixLength: UInt8
    public let gatewayIp: String?
    public let binding: NetworkBinding

    init(_ raw: allblue_wifi_info_t) {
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
    context.assumingMemoryBound(to: WifiHotspotInfo?.self).pointee = WifiHotspotInfo(raw.pointee)
}

public enum WifiHotspot {
    public static func scanAccessPoints(timeout: TimeInterval) async throws -> [WifiAccessPoint] {
        try await offload {
            var points: [WifiAccessPoint] = []
            try withUnsafeMutablePointer(to: &points) { context in
                try check(allblue_wifi_scan(try milliseconds(timeout), { raw, context in
                    guard let raw, let context, let security = WifiSecurity(rawValue: raw.pointee.security) else { return }
                    context.assumingMemoryBound(to: [WifiAccessPoint].self).pointee.append(
                        WifiAccessPoint(ssid: String(cString: raw.pointee.ssid), security: security))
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
    public static func connect(_ config: WifiHotspotConfig) async throws -> WifiHotspotSession {
        try await offload {
            let strings = Strings()
            defer { withExtendedLifetime(strings) {} }
            var raw = allblue_wifi_config_t()
            raw.struct_size = UInt32(MemoryLayout.size(ofValue: raw))
            switch config.ssid {
            case .exact(let ssid): raw.ssid = try strings.copy(ssid)
            case .prefix(let ssid): raw.ssid = try strings.copy(ssid); raw.match_prefix = 1
            }
            raw.passphrase = try strings.copy(config.passphrase)
            raw.security = config.security.rawValue
            raw.persistent = config.joinOnce ? 0 : 1
            raw.timeout_ms = try milliseconds(config.timeout)
            var pointer: OpaquePointer?
            var info: WifiHotspotInfo?
            try withUnsafeMutablePointer(to: &info) { try check(allblue_wifi_connect(&raw, captureInfo, $0, &pointer)) }
            guard let pointer, let info else {
                _ = allblue_wifi_session_close(pointer)
                throw ALLBlueError(code: .internalError, message: "Missing hotspot session information")
            }
            return WifiHotspotSession(pointer, info: info)
        }
    }
}
