import CALLBlue
import Foundation

/// A single total timeout covers access preparation, attempts and delays.
public struct OpenRetry: Sendable {
    public let maxAttempts: UInt32
    public let delay: TimeInterval
    public let timeout: TimeInterval

    public init(maxAttempts: UInt32, delay: TimeInterval, timeout: TimeInterval) {
        self.maxAttempts = maxAttempts
        self.delay = delay
        self.timeout = timeout
    }
}

enum NativeEndpointKind: Int32 {
    case ble = 1, classic, usb, serial, tcp, udp
}

typealias NativeOpen = (NativeEndpointKind, UnsafeRawPointer, inout OpaquePointer?) -> allblue_status_t

final class OpenControl: @unchecked Sendable {
    let pointer: OpaquePointer

    init(_ retry: OpenRetry?) throws {
        var handle: OpaquePointer?
        if let retry {
            guard retry.maxAttempts > 0, retry.delay >= 0, retry.timeout > 0 else {
                throw ALLBlueError.invalid("Expected positive attempts and timeout, and nonnegative delay")
            }
            var options = allblue_open_retry_t()
            options.struct_size = UInt32(MemoryLayout.size(ofValue: options))
            options.max_attempts = retry.maxAttempts
            options.delay_ms = try milliseconds(retry.delay)
            options.timeout_ms = try milliseconds(retry.timeout)
            try check(allblue_open_control_new(&options, &handle))
        } else {
            try check(allblue_open_control_new(nil, &handle))
        }
        pointer = handle!
    }

    func open(_ kind: NativeEndpointKind, _ typed: UnsafeRawPointer, _ interactive: Bool,
              _ channel: inout OpaquePointer?) -> allblue_status_t {
        var endpoint = allblue_endpoint_t()
        endpoint.struct_size = UInt32(MemoryLayout.size(ofValue: endpoint))
        endpoint.kind = kind.rawValue
        endpoint.options = typed
        var options = allblue_open_options_t()
        options.struct_size = UInt32(MemoryLayout.size(ofValue: options))
        options.interactive = interactive ? 1 : 0
        options.control = pointer
        return allblue_open_with_options(&endpoint, &options, &channel)
    }

    func cancel() { allblue_open_control_cancel(pointer) }
    deinit { allblue_open_control_free(pointer) }
}
