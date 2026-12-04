import CALLBlue
import Foundation

private final class DriverAttachment {
    let driver: any CustomDriver
    var sink: DriverSink?
    private var retainedByNative = true
    private let lock = NSLock()

    init(_ driver: any CustomDriver) { self.driver = driver }

    static func context(_ pointer: UnsafeMutableRawPointer?) -> DriverAttachment {
        Unmanaged<DriverAttachment>.fromOpaque(pointer!).takeUnretainedValue()
    }

    func release(_ pointer: UnsafeMutableRawPointer) {
        let release = lock.whileLocked {
            defer { retainedByNative = false }
            return retainedByNative
        }
        if release { Unmanaged<DriverAttachment>.fromOpaque(pointer).release() }
    }
}

private func driverStatus(_ operation: () throws -> Void) -> allblue_status_t {
    do { try operation(); return ALLBLUE_OK }
    catch let error as ALLBlueError { return allblue_status_t(rawValue: error.code.rawValue) }
    catch is CancellationError { return ALLBLUE_ERR_CANCELLED }
    catch { return ALLBLUE_ERR_IO }
}

func attachCustomDriver(_ endpoint: CustomEndpoint) throws -> ALLBlueChannel {
    let attachment = DriverAttachment(endpoint.driver)
    let context = Unmanaged.passRetained(attachment).toOpaque()
    var table = allblue_custom_driver_v2_t()
    table.struct_size = UInt32(MemoryLayout.size(ofValue: table))
    table.driver_ctx = context
    table.framing = endpoint.framing.rawValue
    table.confirmation = endpoint.confirmation.rawValue
    table.observes_submission = endpoint.observesSubmission ? 1 : 0
    table.attach = { context, pointer in
        driverStatus {
            guard let pointer else { throw ALLBlueError.invalid("Missing driver sink") }
            let attachment = DriverAttachment.context(context)
            let sink = DriverSink(pointer)
            attachment.sink = sink
            try attachment.driver.attach(sink)
        }
    }
    table.detach = { context, _ in
        let attachment = DriverAttachment.context(context)
        guard let sink = attachment.sink else { return }
        attachment.driver.detach(sink)
        sink.detach()
        attachment.sink = nil
    }
    table.max_packet_size = { context in max(0, DriverAttachment.context(context).driver.maxPacketSize) }
    table.is_write_ready = { context in DriverAttachment.context(context).driver.writeReady ? 1 : 0 }
    table.write_packet = { context, bytes, count, raw, confirmed, uncertain in
        driverStatus {
            let payload = Data(UnsafeBufferPointer(start: bytes, count: count))
            let control = DriverWriteControl(raw)
            defer { control.expire() }
            let result = try DriverAttachment.context(context).driver.writePacket(payload, control: control)
            guard (0...count).contains(result.confirmedBytes) else {
                throw ALLBlueError.invalid("Invalid driver write count")
            }
            confirmed?.pointee = result.confirmedBytes
            uncertain?.pointee = result.deliveryUnknown ? 1 : 0
            if let error = result.error { throw ALLBlueError(code: error, message: "Custom driver write failed") }
        }
    }
    if endpoint.ownership == .transferred {
        table.close = { context in
            driverStatus {
                guard let driver = DriverAttachment.context(context).driver as? any TransferableCustomDriver else {
                    throw ALLBlueError.invalid("Transferred driver requires close")
                }
                try driver.close()
            }
        }
    }
    table.destroy = { context in
        if let context { DriverAttachment.context(context).release(context) }
    }
    let gatt = endpoint.driver as? any CustomGatt
    var provider = customGattTable(observesMtu: gatt?.observesMtu ?? false)
    var channel: OpaquePointer?
    do {
        try withUnsafePointer(to: &provider) { pointer in
            table.gatt = gatt == nil ? nil : pointer
            try check(allblue_open_custom_v2(&table, endpoint.ownership.rawValue, endpoint.readBufferCapacity,
                                             endpoint.writeMode.rawValue, &channel))
        }
        guard let channel else { throw ALLBlueError(code: .internalError, message: "Missing custom channel") }
        return gatt == nil ? ALLBlueChannel(channel) : ALLBlueBleChannel(channel)
    } catch {
        attachment.release(context)
        throw error
    }
}

private func customGattTable(observesMtu: Bool) -> allblue_custom_gatt_t {
    var table = allblue_custom_gatt_t()
    table.struct_size = UInt32(MemoryLayout.size(ofValue: table))
    table.observes_mtu = observesMtu ? 1 : 0
    table.profile_info = { context, out in
        driverStatus {
            guard let out else { throw ALLBlueError.invalid("Missing GATT profile storage") }
            let profile = try gattDriver(context).profileInfo()
            try copyUuid(profile.serviceUuid, to: &out.pointee.service_uuid)
            try copyUuid(profile.writeUuid, to: &out.pointee.write_uuid)
            try copyUuid(profile.notifyUuid, to: &out.pointee.notify_uuid)
            try copyUuid(profile.flowUuid, to: &out.pointee.flow_uuid)
            out.pointee.write_with_response = profile.writeWithResponse ? 1 : 0
            out.pointee.write_mode = profile.writeMode.rawValue
        }
    }
    table.read_value = { context, service, characteristic, timeout, data, capacity, length in
        driverStatus {
            guard let characteristic, let data, let length else {
                throw ALLBlueError.invalid("Missing GATT read storage")
            }
            let value = try gattDriver(context).readCharacteristic(String(cString: characteristic),
                serviceUuid: service.map(String.init(cString:)), timeout: TimeInterval(timeout) / 1000)
            guard value.count <= capacity else {
                throw ALLBlueError(code: .packetTooBig, message: "Custom GATT value exceeds the buffer")
            }
            value.copyBytes(to: data, count: value.count)
            length.pointee = value.count
        }
    }
    table.mtu = { context, limit, out in
        driverStatus {
            guard let out else { throw ALLBlueError.invalid("Missing GATT MTU storage") }
            let mtu = try gattDriver(context).mtu(peerLimit: limit == 0 ? nil : limit)
            out.pointee.att_mtu = mtu.attMtu ?? 0
            out.pointee.max_write_payload = mtu.maxWritePayload ?? 0
            out.pointee.peer_limit = mtu.peerLimit ?? 0
            out.pointee.effective_payload = mtu.effectivePayload
        }
    }
    return table
}

private func gattDriver(_ context: UnsafeMutableRawPointer?) throws -> any CustomGatt {
    guard let driver = DriverAttachment.context(context).driver as? any CustomGatt else {
        throw ALLBlueError(code: .unsupported, message: "Custom driver has no GATT capability")
    }
    return driver
}

private func copyUuid<T>(_ value: String?, to destination: inout T) throws {
    let bytes = (value ?? "").utf8
    try withUnsafeMutableBytes(of: &destination) { output in
        guard bytes.count < output.count, !bytes.contains(0) else { throw ALLBlueError.invalid("Invalid GATT UUID") }
        for (index, byte) in bytes.enumerated() { output[index] = byte }
        output[bytes.count] = 0
    }
}
