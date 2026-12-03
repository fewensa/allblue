import CALLBlue
import Foundation

public struct NetDetail: Sendable {
    public let host: String
    public let port: UInt16
    public let `protocol`: NetProtocol
    public let binding: NetworkBinding
    public let hostname, serviceType, serviceInstanceName: String?
    public let txtRecords: [(key: String, value: Data)]
    public let rawProbeResponse: Data

    init(_ pointer: UnsafePointer<allblue_net_detail_t>) {
        let raw = pointer.pointee
        serviceInstanceName = allblue_net_service_instance_name(pointer).map(String.init(cString:))
        host = String(cString: raw.host)
        port = raw.port
        self.protocol = raw.protocol == 0 ? .tcp : .udp
        binding = NetworkBinding(raw.bind)
        hostname = raw.hostname.map(String.init(cString:))
        serviceType = raw.service_type.map(String.init(cString:))
        txtRecords = UnsafeBufferPointer(start: raw.txt_records, count: raw.txt_count).map {
            (String(cString: $0.key), Data(UnsafeBufferPointer(start: $0.value, count: $0.length)))
        }
        rawProbeResponse = Data(UnsafeBufferPointer(start: raw.raw_probe_response, count: raw.raw_probe_length))
    }
}
public enum UdpProbeTarget: Sendable {
    case subnetBroadcast, globalBroadcast, multicast(String), unicast(String)
}
public struct UdpProbeSpec: Sendable {
    public var port: UInt16
    public var payload: Data
    public var target: UdpProbeTarget
    public var interval: TimeInterval
    public var localPort: UInt16 {
        get { responsePort }
        set { responsePort = newValue }
    }
    public var responsePort: UInt16

    public init(port: UInt16, payload: Data, target: UdpProbeTarget, interval: TimeInterval, responsePort: UInt16 = 0) {
        self.port = port
        self.payload = payload
        self.target = target
        self.interval = interval
        self.responsePort = responsePort
    }
}
public struct NetDiscoveryOptions: Sendable {
    public var bind: NetworkBinding?
    public var udpProbes: [UdpProbeSpec] = []
    public var mdnsServiceTypes: [String] = []
    public var tcpCandidates: [(host: String, port: UInt16)] = []
    public var deduplicateResponses = true
    public var mdnsDestination: String?
    public init() {}

    func start(_ context: UnsafeMutableRawPointer, _ pointer: inout OpaquePointer?) throws {
        let strings = Strings()
        var payloads: [UnsafeMutableBufferPointer<UInt8>] = []
        defer {
            for payload in payloads { payload.deallocate() }
            withExtendedLifetime(strings) {}
        }
        let probes = try udpProbes.map { probe in
            var raw = allblue_udp_probe_t()
            raw.port = probe.port
            raw.interval_ms = try milliseconds(probe.interval)
            raw.response_port = probe.responsePort
            let bytes = UnsafeMutableBufferPointer<UInt8>.allocate(capacity: probe.payload.count)
            _ = probe.payload.copyBytes(to: bytes)
            payloads.append(bytes)
            raw.payload = UnsafePointer(bytes.baseAddress)
            raw.payload_len = bytes.count
            switch probe.target {
            case .subnetBroadcast: raw.target = 0
            case .globalBroadcast: raw.target = 1
            case .multicast(let host): raw.target = 2; raw.host = try strings.copy(host)
            case .unicast(let host): raw.target = 3; raw.host = try strings.copy(host)
            }
            return raw
        }
        let candidates = try tcpCandidates.map { allblue_net_candidate_t(host: try strings.copy($0.host), port: $0.port) }
        let services = try mdnsServiceTypes.map { try strings.copy($0) }
        var raw = allblue_net_discovery_options_t()
        raw.struct_size = UInt32(MemoryLayout.size(ofValue: raw))
        raw.repeat_responses = deduplicateResponses ? 0 : 1
        raw.mdns_destination = try strings.copy(mdnsDestination)
        try strings.withBinding(bind) { binding in
            raw.bind = binding
            try probes.withUnsafeBufferPointer { p in
                raw.udp_probes = p.baseAddress
                raw.udp_probe_count = p.count
                try candidates.withUnsafeBufferPointer { c in
                    raw.tcp_candidates = c.baseAddress
                    raw.tcp_candidate_count = c.count
                    try services.withUnsafeBufferPointer { s in
                        raw.mdns_service_types = s.baseAddress
                        raw.mdns_service_count = s.count
                        try check(allblue_discover_net(&raw, { detail, context in
                            guard let detail, let context else { return }
                            let sink = Unmanaged<CallbackBox<ALLBlueDevice>>.fromOpaque(context).takeUnretainedValue()
                            sink.receive(ALLBlueDevice(NetDetail(detail)))
                        }, context, &pointer))
                    }
                }
            }
        }
    }
}
