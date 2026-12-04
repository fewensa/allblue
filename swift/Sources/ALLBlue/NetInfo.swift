import CALLBlue

/// The TCP socket addresses observed after connect. Missing sides remain nil.
public struct NetInfo: Equatable, Sendable {
    public let localIp, remoteIp: String?
    public let localPort, remotePort: UInt16?
    public let localScopeId, remoteScopeId: UInt32?

    init?(_ channel: OpaquePointer) {
        var raw = allblue_net_info_t()
        guard allblue_channel_net_info(channel, &raw) == ALLBLUE_OK else { return nil }
        func address<T>(_ bytes: T) -> String? {
            withUnsafeBytes(of: bytes) { buffer in
                let prefix = buffer.prefix(while: { $0 != 0 })
                return prefix.isEmpty ? nil : String(decoding: prefix, as: UTF8.self)
            }
        }
        localIp = address(raw.local_ip)
        remoteIp = address(raw.remote_ip)
        localPort = localIp == nil ? nil : raw.local_port
        remotePort = remoteIp == nil ? nil : raw.remote_port
        localScopeId = raw.local_scope_id == 0 ? nil : raw.local_scope_id
        remoteScopeId = raw.remote_scope_id == 0 ? nil : raw.remote_scope_id
    }
}
