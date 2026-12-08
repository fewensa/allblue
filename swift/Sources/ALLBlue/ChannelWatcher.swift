import CALLBlue
import Foundation

public enum PacketKind: UInt8, Sendable { case data, flowControl }

public struct ALLBluePacket: Sendable {
    public let kind: PacketKind
    public let remoteIp, source: String?
    public let remotePort: UInt16?
    public let data: Data
    public let serviceUuid: String?
    public let characteristicUuid: String?
}

// A stream can finish from a native callback before registration returns its ID.
private final class StreamWatches: @unchecked Sendable {
    private let subscriptions: Subscriptions
    private let lock = NSLock()
    private var ids: [UInt64]? = []

    init(_ subscriptions: Subscriptions) { self.subscriptions = subscriptions }

    func add(_ id: UInt64) {
        let finished = lock.whileLocked {
            guard ids != nil else { return true }
            ids?.append(id)
            return false
        }
        if finished { remove([id]) }
    }

    func finish() {
        let current = lock.whileLocked {
            defer { ids = nil }
            return ids ?? []
        }
        if !current.isEmpty { remove(current) }
    }

    private func remove(_ ids: [UInt64]) {
        ioQueue.async { [subscriptions] in
            for id in ids { subscriptions.remove(id) }
        }
    }
}

extension ALLBlueChannel {
    /// Yields one event per incoming packet. BLE notifications can identify their source.
    public func watchPackets() -> AsyncStream<ALLBluePacket> {
        AsyncStream(bufferingPolicy: .bufferingNewest(256)) { sink in
            let box = CallbackBox<ALLBluePacket> { sink.yield($0) }
            let watches = StreamWatches(subscriptions)
            sink.onTermination = { _ in watches.finish() }
            do {
                let handle = try native.acquire()
                let finish: @Sendable () -> Void = { sink.finish() }
                watches.add(try registerStreamEnd(handle, finish: finish))
                watches.add(try subscriptions.add(handle: handle, box: box, register: { pointer, context, id in
                    try check(allblue_channel_watch_packet_details(pointer, { detail, context in
                        guard let packet = detail?.pointee, let context else { return }
                        let box = Unmanaged<CallbackBox<ALLBluePacket>>.fromOpaque(context).takeUnretainedValue()
                        box.receive(ALLBluePacket(kind: PacketKind(rawValue: packet.kind) ?? .data,
                            remoteIp: packet.remote_ip.map(String.init(cString:)), source: packet.source.map(String.init(cString:)),
                            remotePort: packet.remote_ip == nil ? nil : packet.remote_port,
                            data: Data(UnsafeBufferPointer(start: packet.data, count: packet.length)),
                            serviceUuid: packet.service_uuid.map(String.init(cString:)),
                            characteristicUuid: packet.characteristic_uuid.map(String.init(cString:))))
                    }, context, &id))
                }, finish: finish))
            } catch { sink.finish() }
        }
    }

    public func watch(queueCapacity: Int = 256) -> AsyncThrowingStream<Data, Error> {
        guard queueCapacity >= 0 else {
            return AsyncThrowingStream { $0.finish(throwing: ALLBlueError.invalid("Negative queue capacity")) }
        }
        return AsyncThrowingStream(bufferingPolicy: .bufferingNewest(queueCapacity == 0 ? 256 : queueCapacity)) { sink in
            let box = CallbackBox<Data> { sink.yield($0) }
            let watches = StreamWatches(subscriptions)
            sink.onTermination = { _ in watches.finish() }
            do {
                let handle = try native.acquire()
                let finish: @Sendable () -> Void = { sink.finish() }
                watches.add(try registerStreamEnd(handle, finish: finish))
                watches.add(try subscriptions.add(handle: handle, box: box, register: { pointer, context, id in
                    try check(allblue_channel_watch(pointer, { bytes, length, context in
                        let box = Unmanaged<CallbackBox<Data>>.fromOpaque(context!).takeUnretainedValue()
                        box.receive(bytes.map { Data(bytes: $0, count: length) } ?? Data())
                    }, context, &id))
                }, finish: finish))
            } catch { sink.finish(throwing: error) }
        }
    }

    public func watchState() -> AsyncStream<ConnectionState> {
        AsyncStream { sink in
            let watches = StreamWatches(subscriptions)
            sink.onTermination = { _ in watches.finish() }
            do {
                watches.add(try registerStateWatch(native.acquire(), receive: { state in
                    sink.yield(state)
                    if state == .disconnected { sink.finish() }
                }, finish: { sink.finish() }))
            } catch { sink.finish() }
        }
    }

    private func registerStreamEnd(_ handle: NativeHandle, finish: @escaping @Sendable () -> Void) throws -> UInt64 {
        try registerStateWatch(handle, receive: { state in
            guard state == .disconnected else { return }
            // Disconnect reaches the state callback before the native packet queue drains.
            // Wait off the callback stack, where native close can join pending callbacks.
            ioQueue.async {
                _ = allblue_channel_close(handle.pointer)
                finish()
            }
        }, finish: finish)
    }

    private func registerStateWatch(
        _ handle: NativeHandle,
        receive: @escaping @Sendable (ConnectionState) -> Void,
        finish: @escaping @Sendable () -> Void
    ) throws -> UInt64 {
        try subscriptions.add(handle: handle, box: CallbackBox(receive), register: { pointer, context, id in
            try check(allblue_channel_watch_state(pointer, { value, context in
                let box = Unmanaged<CallbackBox<ConnectionState>>.fromOpaque(context!).takeUnretainedValue()
                if let state = ConnectionState(rawValue: value) { box.receive(state) }
            }, context, &id))
        }, finish: finish)
    }
}
