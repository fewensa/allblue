import CALLBlue
import Foundation

public enum NetProtocol: Int32, Sendable { case tcp, udp }

public struct NetworkBinding: Sendable {
    public var interfaceName: String?
    public var interfaceIndex: UInt32
    public var localIp: String?
    public var networkHandle: UInt64

    public init(interfaceName: String? = nil, interfaceIndex: UInt32 = 0,
                localIp: String? = nil, networkHandle: UInt64 = 0) {
        self.interfaceName = interfaceName
        self.interfaceIndex = interfaceIndex
        self.localIp = localIp
        self.networkHandle = networkHandle
    }

    init(_ raw: allblue_network_binding_t) {
        self.init(interfaceName: raw.interface_name.map(String.init(cString:)), interfaceIndex: raw.interface_index,
                  localIp: raw.local_ip.map(String.init(cString:)), networkHandle: raw.network_handle)
    }
}

public struct TcpKeepalive: Sendable {
    public var idleSeconds, intervalSeconds, retries: UInt32
    public init(idleSeconds: UInt32 = 10, intervalSeconds: UInt32 = 3, retries: UInt32 = 3) {
        self.idleSeconds = idleSeconds
        self.intervalSeconds = intervalSeconds
        self.retries = retries
    }
}

public struct TcpEndpoint: Sendable {
    public var host: String
    public var port: UInt16
    public var wifi: WifiHotspotConfig?
    public var bind: NetworkBinding?
    public var connectTimeout: TimeInterval = 5
    public var noDelay = true
    public var keepalive: TcpKeepalive? = TcpKeepalive()
    public var receiveBufferSize = 0
    public var readBufferCapacity = 0
    public var overflowPolicy: OverflowPolicy = .default
    public var sendBufferSize = 0
    public init(host: String, port: UInt16, bind: NetworkBinding? = nil, wifi: WifiHotspotConfig? = nil) {
        self.host = host
        self.port = port
        self.bind = bind
        self.wifi = wifi
    }
}

public struct UdpEndpoint: Sendable {
    public var remoteHost: String
    public var remotePort: UInt16
    public var wifi: WifiHotspotConfig?
    public var bind: NetworkBinding?
    public var localPort: UInt16 = 0
    public var broadcast = false
    public var multicastGroup: String?
    public var maxDatagramSize: UInt16 = 1472
    public init(remoteHost: String, remotePort: UInt16, bind: NetworkBinding? = nil, wifi: WifiHotspotConfig? = nil) {
        self.remoteHost = remoteHost
        self.remotePort = remotePort
        self.bind = bind
        self.wifi = wifi
    }
}

extension Strings {
    func withWifi<T>(_ config: WifiHotspotConfig?, _ body: (UnsafePointer<allblue_wifi_config_t>?) throws -> T) throws -> T {
        guard let config else { return try body(nil) }
        var raw = try config.native(self)
        return try withUnsafePointer(to: &raw, body)
    }
    func withBinding<T>(_ binding: NetworkBinding?, _ body: (UnsafePointer<allblue_network_binding_t>?) throws -> T)
        throws -> T {
        guard let binding else { return try body(nil) }
        var raw = allblue_network_binding_t()
        raw.interface_name = try copy(binding.interfaceName)
        raw.interface_index = binding.interfaceIndex
        raw.local_ip = try copy(binding.localIp)
        raw.network_handle = binding.networkHandle
        return try withUnsafePointer(to: &raw, body)
    }
}

extension TcpEndpoint {
    func open(_ strings: Strings, _ channel: inout OpaquePointer?, using open: NativeOpen) throws {
        guard receiveBufferSize >= 0, sendBufferSize >= 0, readBufferCapacity >= 0 else { throw ALLBlueError.invalid("Negative buffer size") }
        var raw = allblue_tcp_endpoint_t()
        raw.struct_size = UInt32(MemoryLayout.size(ofValue: raw))
        raw.host = try strings.copy(host)
        raw.port = port
        raw.enable_nagle = noDelay ? 0 : 1
        raw.disable_keepalive = keepalive == nil ? 1 : 0
        raw.keepalive_idle_secs = keepalive?.idleSeconds ?? 0
        raw.keepalive_interval_secs = keepalive?.intervalSeconds ?? 0
        raw.keepalive_retries = keepalive?.retries ?? 0
        raw.connect_timeout_ms = try milliseconds(connectTimeout)
        raw.recv_buffer_size = receiveBufferSize
        raw.read_buffer_capacity = readBufferCapacity
        raw.overflow_policy = overflowPolicy.rawValue
        raw.send_buffer_size = sendBufferSize
        try strings.withBinding(bind) {
            raw.bind = $0
            try strings.withWifi(wifi) {
                raw.wifi = $0
                    try check(open(.tcp, &raw, &channel))
            }
        }
    }
}

extension UdpEndpoint {
    func open(_ strings: Strings, _ channel: inout OpaquePointer?, using open: NativeOpen) throws {
        var raw = allblue_udp_endpoint_t()
        raw.struct_size = UInt32(MemoryLayout.size(ofValue: raw))
        raw.remote_host = try strings.copy(remoteHost)
        raw.remote_port = remotePort
        raw.local_port = localPort
        raw.broadcast = broadcast ? 1 : 0
        raw.multicast_group = try strings.copy(multicastGroup)
        raw.max_datagram_size = maxDatagramSize
        try strings.withBinding(bind) {
            raw.bind = $0
            try strings.withWifi(wifi) {
                raw.wifi = $0
                    try check(open(.udp, &raw, &channel))
            }
        }
    }
}
