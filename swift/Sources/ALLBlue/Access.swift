import CALLBlue
import Foundation

public enum AccessStatus: Int32, Sendable {
    case ready, permissionNeeded, selectionNeeded, pairingNeeded, poweredOff, denied
    case unsupported, requiresOperation, unknown, cancelled, timeout, missingConfiguration, unavailable
}

public enum AccessRequest: Sendable {
    case discover(Transport)
    case localNetwork
    case open(ALLBlueEndpoint)
    case select(ALLBlueEndpoint)
    case pair(ALLBlueEndpoint)
    case scopedPair(ALLBlueEndpoint, PairingHandler)

    public static func pair(_ endpoint: ALLBlueEndpoint, handler: @escaping PairingHandler) -> AccessRequest {
        .scopedPair(endpoint, handler)
    }
}

public struct AccessResult: Sendable {
    public let status: AccessStatus
    public let endpoint: ALLBlueEndpoint?
    public let message: String?

    init(status: AccessStatus, endpoint: ALLBlueEndpoint?, message: String? = nil) {
        self.status = status
        self.endpoint = endpoint
        self.message = message
    }
}

extension ALLBlue {
    /// Read readiness without prompting, selecting or pairing.
    public static func accessStatus(_ request: AccessRequest, timeout: TimeInterval? = nil) async throws -> AccessResult {
        try await access(request, false, timeout)
    }

    /// Permit platform interaction for this specific request.
    public static func requestAccess(_ request: AccessRequest, timeout: TimeInterval? = nil) async throws -> AccessResult {
        try await access(request, true, timeout)
    }
}

private func access(_ request: AccessRequest, _ interactive: Bool, _ timeout: TimeInterval?) async throws -> AccessResult {
    try Task.checkCancellation()
    if interactive, case .scopedPair(let target, let handler) = request {
        guard case .classic = target else {
            throw ALLBlueError.invalid("A pairing handler requires a Classic endpoint")
        }
        let dialog = try PairingDialog(timeout: timeout ?? 30)
        return try await dialog.run(handler: handler) {
            try evaluate(request, true, nil, dialog)
        }
    }
    let control = try OpenControl(timeout.map { OpenRetry(maxAttempts: 1, delay: 0, timeout: $0) })
    return try await withTaskCancellationHandler {
        try await offload { try evaluate(request, interactive, control) }
    } onCancel: { control.cancel() }
}

private func evaluate(_ request: AccessRequest, _ interactive: Bool, _ control: OpenControl?,
                      _ dialog: PairingDialog? = nil) throws -> AccessResult {
    var raw = allblue_access_request_t()
    raw.struct_size = UInt32(MemoryLayout.size(ofValue: raw))
    raw.control = control?.pointer
    let endpoint: ALLBlueEndpoint?
    switch request {
    case .discover(let transport): raw.operation = 1; raw.transport = transport.rawValue; endpoint = nil
    case .localNetwork: raw.operation = 5; endpoint = nil
    case .open(let target): raw.operation = 2; endpoint = target
    case .select(let target): raw.operation = 3; endpoint = target
    case .pair(let target), .scopedPair(let target, _): raw.operation = 4; endpoint = target
    }

    func run(_ kind: NativeEndpointKind?, _ options: UnsafeRawPointer?) throws -> AccessResult {
        var input = allblue_endpoint_t()
        input.struct_size = UInt32(MemoryLayout.size(ofValue: input))
        input.kind = kind?.rawValue ?? 0
        input.options = options
        var output: OpaquePointer?
        var unsupported = false
        try withUnsafePointer(to: &input) { pointer in
            raw.endpoint = kind == nil ? nil : pointer
            if let dialog {
                let status = allblue_request_access_with_pairing_dialog(&raw, dialog.pointer, &output)
                unsupported = status == ALLBlueError.Code.unsupported.rawValue
                if !unsupported { try PairingDialog.checkStatus(status) }
            } else {
                let status = interactive ? allblue_request_access(&raw, &output) : allblue_access_status(&raw, &output)
                try check(status)
            }
        }
        guard let output else {
            if unsupported { return AccessResult(status: .unsupported, endpoint: nil) }
            throw ALLBlueError(code: .internalError, message: "Missing native access result")
        }
        defer { allblue_access_result_free(output) }
        let status = AccessStatus(rawValue: allblue_access_result_status(output)) ?? .unknown
        let message = allblue_access_result_message(output).map { String(cString: $0) }
        guard status == .ready, let target = allblue_access_result_endpoint(output) else {
            return AccessResult(status: status, endpoint: nil, message: message)
        }
        guard let endpoint, target.pointee.kind == kind?.rawValue, let typed = target.pointee.options else {
            throw ALLBlueError(code: .internalError, message: "Invalid native access endpoint")
        }
        return AccessResult(status: status, endpoint: resolve(endpoint, typed), message: message)
    }

    guard let endpoint else { return try run(nil, nil) }
    var result: AccessResult?
    let parser = try endpoint.withNative { kind, typed in
        result = try run(kind, typed)
    }
    parser?.release()
    guard let result else {
        throw ALLBlueError(code: .internalError, message: "Missing access outcome")
    }
    return result
}

private func resolve(_ input: ALLBlueEndpoint, _ options: UnsafeRawPointer) -> ALLBlueEndpoint {
    switch input {
    case let .ble(_, profile, service, write, notify, flow, response, mode, chunk, config, timeout, order,
                  preferred, stall, fallback, candidates, delay):
        let raw = options.assumingMemoryBound(to: allblue_ble_open_opts_t.self).pointee
        return .ble(deviceId: raw.device_id.map(String.init(cString:)) ?? "", profile: profile, serviceUuid: service,
                    writeUuid: write, notifyUuid: notify, flowUuid: flow, writeWithResponse: response,
                    writeMode: mode, overrideChunkSize: chunk, customFlow: config, connectTimeout: timeout,
                    serviceSelectionOrder: order, preferredMtu: preferred, writeStallTimeout: stall,
                    ivtFallbackOnCreditTimeout: fallback, profileCandidates: candidates, interChunkDelay: delay)
    case let .classic(_, uuid, _, secure, timeout, capacity, policy, channel):
        let raw = options.assumingMemoryBound(to: allblue_classic_open_opts_t.self).pointee
        return .classic(deviceId: raw.device_id.map(String.init(cString:)) ?? "", sppUuid: uuid,
                        mfiProtocol: raw.mfi_protocol.map(String.init(cString:)), secure: secure, connectTimeout: timeout,
                        readBufferCapacity: capacity, overflowPolicy: policy, rfcommChannel: channel)
    case let .usb(vid, pid, serial, interface, input, output, backend, timeout, _, configuration, alternate, detach, zlp):
        let raw = options.assumingMemoryBound(to: allblue_usb_open_opts_t.self).pointee
        return .usb(vid: vid, pid: pid, serialNumber: serial, interfaceNumber: interface, inEndpoint: input,
                    outEndpoint: output, backend: backend, openTimeout: timeout, deviceId: raw.device_id.map(String.init(cString:)),
                    configurationValue: configuration, alternateSetting: alternate, detachKernelDriver: detach,
                    zeroLengthInPolicy: zlp)
    case let .serial(_, rate, bits, parity, stops, flow):
        let raw = options.assumingMemoryBound(to: allblue_serial_open_opts_t.self).pointee
        return .serial(path: raw.path.map(String.init(cString:)) ?? "", baudRate: rate, dataBits: bits,
                       parity: parity, stopBits: stops, flowControl: flow)
    case .tcp, .udp: return input
    }
}
