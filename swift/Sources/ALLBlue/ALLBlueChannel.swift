import CALLBlue
import Foundation

public final class ALLBlueChannel: @unchecked Sendable {
    public let netInfo: NetInfo?
    let native: HandleSlot
    let subscriptions = Subscriptions()
    private let lock = NSLock()
    private var parser: Unmanaged<FlowBox>?
    // A native parser may replace itself. In that case native removal disables
    // new calls but leaves existing callback stacks to unwind.
    private var retired: [Unmanaged<FlowBox>] = []
    private var replacing = false
    private var closed = false

    init(_ pointer: OpaquePointer, parser: Unmanaged<FlowBox>? = nil, netInfo: NetInfo? = nil) {
        self.netInfo = netInfo
        native = HandleSlot(pointer)
        self.parser = parser
    }

    public var state: ConnectionState {
        (try? native.use { ConnectionState(rawValue: allblue_channel_state($0)) }) ?? .disconnected
    }

    public var maxPacketSize: Int { (try? native.use { allblue_channel_max_packet_size($0) }) ?? 0 }

    public func write(_ data: Data, mode: WriteMode = .default) async throws {
        try await offload { [self] in
            try data.withUnsafeBytes { bytes in
                try native.use { pointer in
                    try check(allblue_channel_write(pointer, bytes.bindMemory(to: UInt8.self).baseAddress,
                                                    bytes.count, mode.rawValue))
                }
            }
        }
    }

    public func write(_ data: Data, withResponse: Bool?, characteristicUuid: String? = nil,
                      mode: WriteMode = .default) async throws {
        try await offload { [self] in
            let strings = Strings()
            defer { withExtendedLifetime(strings) {} }
            let uuid = try strings.copy(characteristicUuid)
            try native.use { channel in
                try data.withUnsafeBytes { bytes in
                    try check(allblue_ble_write_characteristic(channel, uuid, withResponse.map { $0 ? 1 : 0 } ?? -1,
                        mode.rawValue, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count))
                }
            }
        }
    }

    public func checkTerminalError() throws {
        try native.use { try check(allblue_channel_terminal_error($0)) }
    }

    public func read(maxBytes: Int = 4096, timeout: TimeInterval = 2) async throws -> Data {
        try await read(maxBytes: maxBytes, until: deadline(timeout))
    }

    private func deadline(_ timeout: TimeInterval) throws -> UInt64 {
        DispatchTime.now().uptimeNanoseconds + UInt64(try milliseconds(timeout)) * 1_000_000
    }

    private func read(maxBytes: Int, until deadline: UInt64) async throws -> Data {
        while true {
            let now = DispatchTime.now().uptimeNanoseconds
            let remaining = now < deadline ? deadline - now : 0
            let ms = UInt32(min(20, (remaining + 999_999) / 1_000_000))
            do {
                return try await offload { [self] in
                    try native.use { pointer in
                        try readBuffer(maxBytes) { bytes, count in allblue_channel_read(pointer, bytes, maxBytes, ms, &count) }
                    }
                }
            } catch let error as ALLBlueError where error.code == .timeout {
                if DispatchTime.now().uptimeNanoseconds >= deadline { throw error }
            }
        }
    }

    public func readExact(length: Int, timeout: TimeInterval = 2) async throws -> Data {
        try Task.checkCancellation()
        let end = try deadline(timeout)
        guard length >= 0 else { throw ALLBlueError.invalid("Negative buffer length") }
        var result = Data()
        result.reserveCapacity(length)
        repeat {
            let chunk = try await read(maxBytes: min(65536, length - result.count), until: end)
            result.append(chunk)
        } while result.count < length
        return result
    }

    public func tryRead(maxBytes: Int = 4096) throws -> Data {
        try native.use { pointer in
            try readBuffer(maxBytes) { bytes, count in allblue_channel_try_read(pointer, bytes, maxBytes, &count) }
        }
    }

    public func clearReadBuffer() throws { try native.use { try check(allblue_channel_clear_read_buffer($0)) } }

    public func setCustomFlow(_ config: CustomFlowConfig?) throws {
        let handle = try native.acquire()
        defer { withExtendedLifetime(handle) {} }
        try lock.whileLocked {
            guard !closed else { throw ALLBlueError.disconnected }
            guard !replacing else { throw ALLBlueError(code: .busy, message: "Flow update in progress") }
            replacing = true
        }
        defer { lock.whileLocked { replacing = false } }
        let next = try withFlow(config) { try check(allblue_channel_set_custom_flow(handle.pointer, $0)) }
        let reentrant = FlowBox.inCallback
        let (drained, alreadyClosed) = lock.whileLocked {
            if let parser { retired.append(parser) }
            parser = closed ? nil : next
            let drained = reentrant ? [] : retired
            if !reentrant { retired.removeAll() }
            return (drained, closed)
        }
        for box in drained { box.release() }
        if alreadyClosed {
            // Close may have raced the installation before its native commit.
            closeNative(handle, releasing: next.map { [$0] } ?? [])
            throw ALLBlueError.disconnected
        }
    }

    private func closeNative(_ handle: NativeHandle, releasing boxes: [Unmanaged<FlowBox>]) {
        _ = allblue_channel_close(handle.pointer)
        if FlowBox.inCallback {
            // An external close waits for every parser, including this one.
            ioQueue.async {
                _ = allblue_channel_close(handle.pointer)
                for box in boxes { box.release() }
            }
        } else {
            for box in boxes { box.release() }
        }
    }

    public func close() {
        guard let handle = native.takeForClose() else { return }
        let boxes = lock.whileLocked {
            closed = true
            if let parser { retired.append(parser) }
            parser = nil
            let boxes = retired
            retired.removeAll()
            return boxes
        }
        closeNative(handle, releasing: boxes)
        subscriptions.close()
    }

    deinit { close() }
}

private func readBuffer(_ capacity: Int,
                        _ read: (UnsafeMutablePointer<UInt8>?, inout Int) -> allblue_status_t) throws -> Data {
    guard capacity >= 0 else { throw ALLBlueError.invalid("Negative buffer length") }
    var data = Data(count: capacity)
    var count = 0
    try data.withUnsafeMutableBytes { bytes in
        try check(read(bytes.bindMemory(to: UInt8.self).baseAddress, &count))
    }
    data.count = count
    return data
}
