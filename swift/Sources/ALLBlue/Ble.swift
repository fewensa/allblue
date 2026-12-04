import CALLBlue
import Foundation

public enum BleAdapterState: Int32, Sendable { case unknown, on, off, unauthorized, unsupported }

public struct BleManufacturerRecord: Sendable, Equatable {
    public let companyId: UInt16
    public let data: Data
}

extension BleDetail {
    init(_ raw: allblue_device_t, services: [String]) {
        rssi = raw.rssi
        connectable = raw.connectable != 0
        manufacturerCompanyId = raw.manufacturer_company_id
        manufacturerData = raw.manufacturer_data.map { Data(bytes: $0, count: raw.manufacturer_data_len) } ?? Data()
        serviceUuids = services
        var ad = allblue_ble_advertisement_t()
        var records: [BleManufacturerRecord] = []
        var serviceBytes: [String: Data] = [:]
        // The borrowed service table still belongs to the callback or snapshot.
        withUnsafePointer(to: raw) { p in
            guard allblue_device_ble_advertisement(p, &ad) == ALLBLUE_OK else { return }
            for i in 0..<ad.manufacturer_record_count {
                var record = allblue_ble_manufacturer_record_t()
                if allblue_device_ble_manufacturer_record(p, i, &record) == ALLBLUE_OK {
                    records.append(.init(companyId: record.company_id,
                        data: record.data.map { Data(bytes: $0, count: record.data_len) } ?? Data()))
                }
            }
            for i in 0..<ad.metadata.service_data_count {
                var entry = allblue_ble_service_data_t()
                if allblue_device_ble_service_data(p, i, &entry) == ALLBLUE_OK, let uuid = entry.uuid {
                    let key = String(decoding: UnsafeRawBufferPointer(start: uuid, count: entry.uuid_len), as: UTF8.self)
                    serviceBytes[key] = entry.data.map { Data(bytes: $0, count: entry.data_len) } ?? Data()
                }
            }
        }
        localName = ad.metadata.local_name.map(String.init(cString:))
        address = ad.address.map(String.init(cString:))
        txPowerDbm = ad.metadata.has_tx_power_level == 0 ? nil : ad.metadata.tx_power_level
        manufacturerRecords = records
        serviceData = serviceBytes
    }
}

public enum BleUuidMatch: Sendable {
    case exact(String), prefix(String), pattern(String)

    fileprivate func native(_ strings: Strings) throws -> allblue_ble_uuid_match_t {
        let kind: Int32, value: String
        switch self {
        case .exact(let s): (kind, value) = (0, s)
        case .prefix(let s): (kind, value) = (1, s)
        case .pattern(let s): (kind, value) = (2, s)
        }
        return try allblue_ble_uuid_match_t(kind: kind, value: strings.copy(value))
    }
}
public struct BleProfileCandidate: Sendable {
    public var service, write: BleUuidMatch
    public var notify, flow: BleUuidMatch?
    public init(service: BleUuidMatch, write: BleUuidMatch, notify: BleUuidMatch? = nil, flow: BleUuidMatch? = nil) {
        self.service = service
        self.write = write
        self.notify = notify
        self.flow = flow
    }

    func native(_ strings: Strings) throws -> allblue_ble_profile_candidate_t {
        try allblue_ble_profile_candidate_t(service: service.native(strings), write: write.native(strings),
            notify: notify?.native(strings) ?? .init(), flow: flow?.native(strings) ?? .init())
    }
}

public struct BleMtu: Sendable, Equatable {
    public let attMtu, maxWritePayload, peerLimit: UInt32?
    public let effectivePayload: UInt32

    public init(attMtu: UInt32? = nil, maxWritePayload: UInt32? = nil, peerLimit: UInt32? = nil,
                effectivePayload: UInt32) {
        self.attMtu = attMtu
        self.maxWritePayload = maxWritePayload
        self.peerLimit = peerLimit
        self.effectivePayload = effectivePayload
    }

    init(_ value: allblue_ble_mtu_t) {
        attMtu = value.att_mtu == 0 ? nil : value.att_mtu
        maxWritePayload = value.max_write_payload == 0 ? nil : value.max_write_payload
        peerLimit = value.peer_limit == 0 ? nil : value.peer_limit
        effectivePayload = value.effective_payload
    }
}
public struct BleProfileInfo: Sendable {
    public let serviceUuid, writeUuid: String
    public let notifyUuid, flowUuid: String?
    public let writeWithResponse: Bool
    public let writeMode: WriteMode

    public init(serviceUuid: String, writeUuid: String, notifyUuid: String? = nil, flowUuid: String? = nil,
                writeWithResponse: Bool, writeMode: WriteMode = .default) {
        self.serviceUuid = serviceUuid
        self.writeUuid = writeUuid
        self.notifyUuid = notifyUuid
        self.flowUuid = flowUuid
        self.writeWithResponse = writeWithResponse
        self.writeMode = writeMode
    }
}

private final class Observer: @unchecked Sendable {
    let pointer: OpaquePointer
    init(_ start: (UnsafeMutablePointer<OpaquePointer?>) throws -> Void) throws {
        var p: OpaquePointer?
        try start(&p)
        guard let p else { throw ALLBlueError.invalid("Missing BLE observer") }
        pointer = p
    }
    deinit { allblue_ble_observer_free(pointer) }

    func stream<T: Sendable>(_ next: @escaping @Sendable (OpaquePointer) throws -> T) -> AsyncThrowingStream<T, Error> {
        AsyncThrowingStream(unfolding: {
            try await withTaskCancellationHandler {
                do { return try await offload { try next(self.pointer) } }
                catch let e as ALLBlueError where e.code == .disconnected || e.code == .cancelled { return nil }
            } onCancel: { allblue_ble_observer_cancel(self.pointer) }
        })
    }
}

public enum ALLBlueBle {
    public static func adapterState() async throws -> BleAdapterState {
        try await offload {
            var v: Int32 = 0
            try check(allblue_ble_adapter_state(&v))
            return BleAdapterState(rawValue: v) ?? .unknown
        }
    }

    public static func watchAdapterState() -> AsyncThrowingStream<BleAdapterState, Error> {
        do {
            return try Observer { try check(allblue_ble_watch_adapter_state($0)) }.stream { p in
                var v: Int32 = 0
                try check(allblue_ble_adapter_state_next(p, .max, &v))
                return BleAdapterState(rawValue: v) ?? .unknown
            }
        } catch { return AsyncThrowingStream { $0.finish(throwing: error) } }
    }
}

public final class ALLBlueBleChannel: ALLBlueChannel, @unchecked Sendable {
    public func readCharacteristic(_ uuid: String, serviceUuid: String? = nil, timeout: TimeInterval = 2) async throws -> Data {
        try await offload { [self] in
            let strings = Strings()
            defer { withExtendedLifetime(strings) {} }
            let svc = try strings.copy(serviceUuid), attr = try strings.copy(uuid), ms = try milliseconds(timeout)
            return try native.use { p in
                try readBuffer(512) { dst, n in allblue_ble_read_characteristic(p, svc, attr, dst, 512, ms, &n) }
            }
        }
    }

    public func mtu() async throws -> BleMtu {
        try await offload { [self] in
            var value = allblue_ble_mtu_t()
            try native.use { try check(allblue_ble_mtu($0, &value)) }
            return BleMtu(value)
        }
    }

    public func watchMtu() -> AsyncThrowingStream<BleMtu, Error> {
        do {
            let observer = try native.use { p in try Observer { try check(allblue_ble_watch_mtu(p, $0)) } }
            return observer.stream { p in
                var value = allblue_ble_mtu_t()
                try check(allblue_ble_mtu_next(p, .max, &value))
                return BleMtu(value)
            }
        } catch { return AsyncThrowingStream { $0.finish(throwing: error) } }
    }

    public func profileInfo() async throws -> BleProfileInfo {
        try await offload { [self] in
            var info = allblue_ble_profile_info_t()
            try native.use { try check(allblue_ble_profile_info($0, &info)) }
            func uuid<T>(_ value: T) -> String {
                withUnsafeBytes(of: value) { String(decoding: $0.prefix(while: { $0 != 0 }), as: UTF8.self) }
            }
            let notify = uuid(info.notify_uuid), flow = uuid(info.flow_uuid)
            return BleProfileInfo(serviceUuid: uuid(info.service_uuid), writeUuid: uuid(info.write_uuid),
                notifyUuid: notify.isEmpty ? nil : notify, flowUuid: flow.isEmpty ? nil : flow,
                writeWithResponse: info.write_with_response != 0, writeMode: WriteMode(rawValue: info.write_mode) ?? .default)
        }
    }
}
