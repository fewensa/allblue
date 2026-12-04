import CALLBlueHid
import Foundation

/// One total deadline covers device lookup, open attempts and retry delays.
public struct HidOpenRetry: Sendable {
    public let maxAttempts: UInt32
    public let delay: TimeInterval
    public let timeout: TimeInterval

    public init(maxAttempts: UInt32, delay: TimeInterval, timeout: TimeInterval) {
        self.maxAttempts = maxAttempts
        self.delay = delay
        self.timeout = timeout
    }
}

final class HidOpenControl: @unchecked Sendable {
    private let pointer: OpaquePointer

    init(_ retry: HidOpenRetry) throws {
        guard retry.maxAttempts > 0, retry.delay >= 0, retry.timeout > 0,
              let delay = UInt32(exactly: try milliseconds(retry.delay)),
              let timeout = UInt32(exactly: try milliseconds(retry.timeout)) else {
            throw ALLBlueHidError.invalid("Expected positive attempts and timeout, and a nonnegative delay within range")
        }
        var options = allblue_hid_open_retry_t()
        options.struct_size = UInt32(MemoryLayout.size(ofValue: options))
        options.max_attempts = retry.maxAttempts
        options.delay_ms = delay
        options.timeout_ms = timeout
        var handle: OpaquePointer?
        try check(allblue_hid_open_control_new(&options, &handle))
        pointer = handle!
    }

    func open(_ id: String) throws -> ALLBlueHidDevice {
        guard !id.utf8.contains(0) else { throw ALLBlueHidError.invalid("Embedded NUL in device ID") }
        var device: OpaquePointer?
        try check(allblue_hid_open_with_control(id, pointer, &device))
        return ALLBlueHidDevice(device!)
    }

    func cancel() { allblue_hid_open_control_cancel(pointer) }
    deinit { allblue_hid_open_control_free(pointer) }
}
