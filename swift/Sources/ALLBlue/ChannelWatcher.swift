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

extension ALLBlueChannel {
    /// Yields one event per incoming packet. BLE notifications can identify their source.
    public func watchPackets() -> AsyncStream<ALLBluePacket> {
        AsyncStream { sink in
            let box = CallbackBox<ALLBluePacket> { sink.yield($0) }
            do {
                let id = try subscriptions.add(handle: native.acquire(), box: box, register: { pointer, context, id in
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
                }, finish: { sink.finish() })
                sink.onTermination = { [subscriptions] _ in ioQueue.async { subscriptions.remove(id) } }
            } catch { sink.finish() }
        }
    }

    public func watch(queueCapacity: Int = 256) -> AsyncThrowingStream<Data, Error> {
        guard queueCapacity >= 0 else {
            return AsyncThrowingStream { $0.finish(throwing: ALLBlueError.invalid("Negative queue capacity")) }
        }
        return AsyncThrowingStream(bufferingPolicy: .bufferingNewest(queueCapacity == 0 ? 256 : queueCapacity)) { sink in
            let box = CallbackBox<Data> { sink.yield($0) }
            do {
                let id = try subscriptions.add(handle: native.acquire(), box: box, register: { pointer, context, id in
                    try check(allblue_channel_watch(pointer, { bytes, length, context in
                        let box = Unmanaged<CallbackBox<Data>>.fromOpaque(context!).takeUnretainedValue()
                        box.receive(bytes.map { Data(bytes: $0, count: length) } ?? Data())
                    }, context, &id))
                }, finish: { sink.finish() })
                sink.onTermination = { [subscriptions] _ in ioQueue.async { subscriptions.remove(id) } }
            } catch { sink.finish(throwing: error) }
        }
    }

    public func watchState() -> AsyncStream<ConnectionState> {
        AsyncStream { sink in
            let box = CallbackBox<ConnectionState> { sink.yield($0) }
            do {
                let id = try subscriptions.add(handle: native.acquire(), box: box, register: { pointer, context, id in
                    try check(allblue_channel_watch_state(pointer, { value, context in
                        let box = Unmanaged<CallbackBox<ConnectionState>>.fromOpaque(context!).takeUnretainedValue()
                        if let state = ConnectionState(rawValue: value) { box.receive(state) }
                    }, context, &id))
                }, finish: { sink.finish() })
                sink.onTermination = { [subscriptions] _ in ioQueue.async { subscriptions.remove(id) } }
            } catch { sink.finish() }
        }
    }
}
