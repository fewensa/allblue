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

    public func clearReadBuffer() throws {
        let handle = try native.acquire()
        defer { withExtendedLifetime(handle) {} }
        try check(allblue_hid_clear_read_buffer(handle.pointer))
    }

    public func writeOutputReport(reportId: UInt8, data: Data) async throws {
        try await offload { [self] in
            let handle = try native.acquire()
            defer { withExtendedLifetime(handle) {} }
            var written = 0
            try data.withUnsafeBytes { bytes in
                try check(allblue_hid_write_output_report(handle.pointer, reportId,
                                                          bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count, &written))
            }
            guard written == data.count else { throw ALLBlueHidError(code: .io, message: "Short output report") }
        }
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
