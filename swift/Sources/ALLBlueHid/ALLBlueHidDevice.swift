import CALLBlueHid
import Foundation

public final class ALLBlueHidDevice: @unchecked Sendable {
    private let native: HandleSlot
    private let subscriptions = Subscriptions()
    init(_ pointer: OpaquePointer) { native = HandleSlot(pointer) }

    public static func devices(filter: (@Sendable (ALLBlueHidInfo) -> Bool)? = nil) async throws -> [ALLBlueHidInfo] {
        try await offload { try snapshot(filter) }
    }

    public static func discover(filter: (@Sendable (ALLBlueHidInfo) -> Bool)? = nil)
        -> AsyncThrowingStream<ALLBlueHidInfo, Error> {
        discovery(filter)
    }

    public static func open(_ info: ALLBlueHidInfo) async throws -> ALLBlueHidDevice {
        try await offload {
            var pointer: OpaquePointer?
            try check(allblue_hid_open(info.id, &pointer))
            return ALLBlueHidDevice(pointer!)
        }
    }

    public static func open(_ info: ALLBlueHidInfo, retry: HidOpenRetry?) async throws -> ALLBlueHidDevice {
        guard let retry else { return try await open(info) }
        try Task.checkCancellation()
        let control = try HidOpenControl(retry)
        return try await withTaskCancellationHandler {
            try await offload { try control.open(info.id) }
        } onCancel: {
            control.cancel()
        }
    }

    public func clearReadBuffer() throws {
        let handle = try native.acquire()
        defer { withExtendedLifetime(handle) {} }
        try check(allblue_hid_clear_read_buffer(handle.pointer))
    }

    public func writeOutputReport(reportId: UInt8, data: Data) async throws {
        let write = try prepareOutput()
        let report = try await offload { try write.execute(reportId: reportId, data: data) }
        if let error = report.error { throw error }
        guard report.confirmedBytes == data.count else { throw ALLBlueHidError(code: .io, message: "Short output report") }
    }

    /// Sends one output report. Counts exclude the report ID and platform padding.
    public func writeReport(
        reportId: UInt8, data: Data, onSubmitted: (@Sendable () -> Void)? = nil
    ) async throws -> HidWriteReport {
        let write = try prepareOutput()
        return try await withCheckedThrowingContinuation { continuation in
            ioQueue.async {
                continuation.resume(with: Result { try write.execute(reportId: reportId, data: data, onSubmitted: onSubmitted) })
            }
        }
    }

    public func cancelWrites() throws {
        let handle = try native.acquire()
        defer { withExtendedLifetime(handle) {} }
        try check(allblue_hid_cancel_writes(handle.pointer))
    }

    func prepareOutput() throws -> PreparedOutputWrite {
        try Task.checkCancellation()
        let handle = try native.acquire()
        defer { withExtendedLifetime(handle) {} }
        var ticket: OpaquePointer?
        try check(allblue_hid_prepare_output_write(handle.pointer, &ticket))
        guard let ticket else { throw ALLBlueHidError(code: .internalError, message: "Missing HID write ticket") }
        return PreparedOutputWrite(ticket)
    }

    public func readInputReport(maxBytes: Int = 4096, timeout: TimeInterval = 2) async throws -> HidInputReport {
        try await offload { [self] in
            let handle = try native.acquire()
            defer { withExtendedLifetime(handle) {} }
            let ms = try milliseconds(timeout)
            var id: UInt8 = 0
            let data = try reportBuffer(maxBytes) { bytes, length in
                allblue_hid_read_input_report(handle.pointer, &id, bytes, maxBytes, ms, &length)
            }
            return HidInputReport(reportId: id, data: data)
        }
    }

    public func sendFeatureReport(reportId: UInt8, data: Data) async throws {
        try await offload { [self] in
            let handle = try native.acquire()
            defer { withExtendedLifetime(handle) {} }
            try data.withUnsafeBytes { bytes in
                try check(allblue_hid_send_feature_report(handle.pointer, reportId,
                                                          bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count))
            }
        }
    }

    public func getFeatureReport(reportId: UInt8, maxBytes: Int = 4096) async throws -> Data {
        try await offload { [self] in
            let handle = try native.acquire()
            defer { withExtendedLifetime(handle) {} }
            return try reportBuffer(maxBytes) { bytes, length in
                allblue_hid_get_feature_report(handle.pointer, reportId, bytes, maxBytes, &length)
            }
        }
    }

    public func watchInputReports(queueCapacity: Int = 256) -> AsyncThrowingStream<HidInputReport, Error> {
        guard queueCapacity >= 0 else {
            return AsyncThrowingStream { $0.finish(throwing: ALLBlueHidError.invalid("Negative queue capacity")) }
        }
        return AsyncThrowingStream(bufferingPolicy: .bufferingNewest(queueCapacity == 0 ? 256 : queueCapacity)) { sink in
            let box = CallbackBox<HidInputReport> { sink.yield($0) }
            do {
                let id = try subscriptions.add(handle: native.acquire(), box: box, register: { pointer, context, id in
                    try check(allblue_hid_watch_input_reports(pointer, { id, bytes, length, context in
                        let box = Unmanaged<CallbackBox<HidInputReport>>.fromOpaque(context!).takeUnretainedValue()
                        box.receive(.init(reportId: id, data: bytes.map { Data(bytes: $0, count: length) } ?? Data()))
                    }, context, &id))
                }, finish: { sink.finish() })
                sink.onTermination = { [subscriptions] _ in ioQueue.async { subscriptions.remove(id) } }
            } catch { sink.finish(throwing: error) }
        }
    }

    public func close() {
        guard let handle = native.takeForClose() else { return }
        _ = allblue_hid_close(handle.pointer)
        subscriptions.close()
    }

    deinit { close() }
}

private func reportBuffer(_ capacity: Int, read: (UnsafeMutablePointer<UInt8>?, inout Int) -> Int32) throws -> Data {
    guard capacity >= 0 else { throw ALLBlueHidError.invalid("Negative report length") }
    var data = Data(count: capacity)
    var length = 0
    try data.withUnsafeMutableBytes { bytes in
        try check(read(bytes.bindMemory(to: UInt8.self).baseAddress, &length))
    }
    data.count = length
    return data
}
