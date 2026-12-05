import CALLBlue
import Foundation

public enum Transport: Int32, Sendable, CaseIterable { case all, ble, classic, usb, serial, net }
public enum ConnectionState: Int32, Sendable { case connecting, connected, disconnecting, disconnected }
public enum WriteMode: Int32, Sendable { case `default`, singlePacket, chunked, ivtFf03, customFlow = 1000 }
public enum BleProfile: Int32, Sendable { case auto, ivtFf00, fscUart, custom = 1000 }
public enum BleServiceSelectionOrder: Int, Sendable { case auto, declarationOrder }
public enum ZeroLengthInPolicy: Int, Sendable { case ignore, emitEmptyPacket, closeStream }
public enum OverflowPolicy: Int, Sendable { case `default`, block, dropOldest, dropNewest }
public enum UsbBackend: Int32, Sendable { case auto, usbPrint, winUsb, libusb }
public enum Parity: UInt8, Sendable { case none, odd, even }
public enum StopBits: UInt8, Sendable { case one = 1, two }
public enum SerialFlowControl: UInt8, Sendable { case none, rtsCts, xonXoff }

public enum ALLBlueEndpoint: Sendable {
    case tcp(TcpEndpoint), udp(UdpEndpoint)
    case ble(deviceId: String, profile: BleProfile = .auto, serviceUuid: String? = nil,
             writeUuid: String? = nil, notifyUuid: String? = nil, flowUuid: String? = nil,
             writeWithResponse: Bool? = nil, writeMode: WriteMode = .default, overrideChunkSize: Int = 0,
             customFlow: CustomFlowConfig? = nil, connectTimeout: TimeInterval = 0,
             serviceSelectionOrder: BleServiceSelectionOrder = .auto, preferredMtu: UInt16? = nil,
             writeStallTimeout: TimeInterval = 0, ivtFallbackOnCreditTimeout: Bool = false,
             profileCandidates: [BleProfileCandidate] = [], interChunkDelay: TimeInterval = 0)
    case classic(deviceId: String, sppUuid: String? = nil, mfiProtocol: String? = nil,
                 secure: Bool = true, connectTimeout: TimeInterval = 0, readBufferCapacity: Int = 0,
                 overflowPolicy: OverflowPolicy = .default, rfcommChannel: UInt8? = nil)
    case usb(vid: UInt16, pid: UInt16, serialNumber: String? = nil, interfaceNumber: UInt8? = nil,
             inEndpoint: UInt8? = nil, outEndpoint: UInt8? = nil, backend: UsbBackend = .auto,
             openTimeout: TimeInterval = 0, deviceId: String? = nil, configurationValue: UInt8? = nil,
             alternateSetting: UInt8? = nil, detachKernelDriver: Bool? = nil, zeroLengthInPolicy: ZeroLengthInPolicy = .ignore)
    case serial(path: String, baudRate: UInt32 = 115_200, dataBits: UInt8 = 8, parity: Parity = .none,
                stopBits: StopBits = .one, flowControl: SerialFlowControl = .none)
}

// Holds UTF-8 buffers for the duration of a synchronous native open.
final class Strings {
    var buffers: [UnsafeMutablePointer<CChar>] = []
    func copy(_ string: String?) throws -> UnsafePointer<CChar>? {
        guard let string else { return nil }
        guard !string.utf8.contains(0) else { throw ALLBlueError.invalid("Embedded NUL in endpoint") }
        guard let buffer = strdup(string) else { throw ALLBlueError(code: .io, message: "Allocation failed") }
        buffers.append(buffer)
        return UnsafePointer(buffer)
    }
    deinit { for buffer in buffers { free(buffer) } }
}

typealias NativeEndpointCall = (NativeEndpointKind, UnsafeRawPointer) throws -> Void

extension ALLBlueEndpoint {
    func open(using open: NativeOpen) throws -> ALLBlueChannel {
        var pointer: OpaquePointer?
        let parser = try withNative { kind, typed in try check(open(kind, typed, &pointer)) }
        guard let pointer else {
            parser?.release()
            throw ALLBlueError(code: .internalError, message: "Missing native channel")
        }
        if case .tcp = self { return ALLBlueChannel(pointer, netInfo: NetInfo(pointer)) }
        if case .ble = self { return ALLBlueBleChannel(pointer, parser: parser) }
        return ALLBlueChannel(pointer, parser: parser)
    }

    func withNative(_ apply: NativeEndpointCall) throws -> Unmanaged<FlowBox>? {
        let strings = Strings()
        defer { withExtendedLifetime(strings) {} }
        switch self {
        case .tcp(let endpoint): try endpoint.withNative(strings, apply)
        case .udp(let endpoint): try endpoint.withNative(strings, apply)
        case let .ble(id, profile, service, write, notify, flow, response, mode, chunk, config, timeout, order,
                      preferred, stall, fallback, candidates, delay):
            guard chunk >= 0 else { throw ALLBlueError.invalid("Negative chunk size") }
            var options = allblue_ble_open_opts_t()
            options.struct_size = UInt32(MemoryLayout.size(ofValue: options))
            options.device_id = try strings.copy(id)
            options.service_selection_order = order.rawValue
            options.profile = profile.rawValue
            options.service_uuid = try strings.copy(service)
            options.write_uuid = try strings.copy(write)
            options.notify_uuid = try strings.copy(notify)
            options.flow_uuid = try strings.copy(flow)
            options.write_with_response = response.map { $0 ? 1 : 0 } ?? -1
            options.write_mode = mode.rawValue
            options.override_chunk_size = chunk
            options.connect_timeout_ms = try milliseconds(timeout)
            if let preferred, !(23...517).contains(preferred) { throw ALLBlueError.invalid("Invalid preferred MTU") }
            options.preferred_mtu = preferred ?? 0
            options.write_stall_timeout_ms = try milliseconds(stall)
            options.ivt_fallback_on_credit_timeout = fallback ? 1 : 0
            options.inter_chunk_delay_ms = try milliseconds(delay)
            let nativeCandidates = try candidates.map { try $0.native(strings) }
            return try withFlow(config) { descriptor in
                options.custom_flow = descriptor
                try nativeCandidates.withUnsafeBufferPointer {
                    options.profile_candidates = $0.baseAddress
                    options.profile_candidate_count = $0.count
                    try apply(.ble, &options)
                }
            }
        case let .classic(id, uuid, mfi, secure, timeout, capacity, policy, channel):
            if let channel, !(1...30).contains(channel) {
                throw ALLBlueError.invalid("RFCOMM channel must be 1 through 30")
            }
            guard capacity >= 0 else { throw ALLBlueError.invalid("Negative read capacity") }
            var options = allblue_classic_open_opts_t()
            options.struct_size = UInt32(MemoryLayout.size(ofValue: options))
            options.device_id = try strings.copy(id)
            options.ring_capacity = capacity
            options.overflow_policy = policy.rawValue
            options.spp_uuid = try strings.copy(uuid)
            options.rfcomm_channel = channel ?? 0
            options.mfi_protocol = try strings.copy(mfi)
            options.secure = secure ? 1 : 0
            options.connect_timeout_ms = try milliseconds(timeout)
            try apply(.classic, &options)
        case let .usb(vid, pid, serial, interface, input, output, backend, timeout, id, configuration, alternate, detach, zlp):
            var options = allblue_usb_open_opts_t()
            options.struct_size = UInt32(MemoryLayout.size(ofValue: options))
            options.device_id = try strings.copy(id)
            options.has_configuration_value = configuration == nil ? 0 : 1
            options.configuration_value = configuration ?? 0
            options.has_alternate_setting = alternate == nil ? 0 : 1
            options.alternate_setting = alternate ?? 0
            options.detach_kernel_driver = detach.map { $0 ? 1 : -1 } ?? 0
            options.vid = vid
            options.pid = pid
            options.serial_number = try strings.copy(serial)
            options.interface_number = interface.map(Int32.init) ?? -1
            options.in_endpoint = input.map(Int32.init) ?? -1
            options.out_endpoint = output.map(Int32.init) ?? -1
            options.android_fd = -1
            options.zero_length_in_policy = zlp.rawValue
            options.backend = backend.rawValue
            options.open_timeout_ms = try milliseconds(timeout)
            try apply(.usb, &options)
        case let .serial(path, rate, bits, parity, stops, flow):
            var options = allblue_serial_open_opts_t()
            options.struct_size = UInt32(MemoryLayout.size(ofValue: options))
            options.path = try strings.copy(path)
            options.baud_rate = rate
            options.data_bits = bits
            options.parity = parity.rawValue
            options.stop_bits = stops.rawValue
            options.flow_control = flow.rawValue
            options.android_fd = -1
            try apply(.serial, &options)
        }
        return nil
    }
}
