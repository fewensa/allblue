import CALLBlue
import Foundation

public struct BleDetail: Sendable {
    public let rssi: Int16
    public let connectable: Bool
    public let manufacturerCompanyId: UInt16
    public let manufacturerData: Data
    public let serviceUuids: [String]
}
public struct ClassicDetail: Sendable {
    public let rssi: Int16
    public let paired: Bool
    public let services: [String]
}
public struct UsbDetail: Sendable {
    public let vid, pid: UInt16
    public let interfaceNumber: UInt8?
    public let serialNumber: String?
}
public struct SerialDetail: Sendable {
    public let path: String
    public let vid, pid: UInt16
    public let serialNumber: String?
}
public enum DeviceDetail: Sendable {
    case ble(BleDetail), classic(ClassicDetail), usb(UsbDetail), serial(SerialDetail), net(NetDetail)
}
public struct ALLBlueDevice: Sendable {
    public let id: String
    public let name: String?
    public let transport: Transport
    public let detail: DeviceDetail

    init?(_ raw: allblue_device_t) {
        guard let transport = Transport(rawValue: raw.transport), let identifier = raw.id else { return nil }
        self.transport = transport
        id = String(cString: identifier)
        name = raw.name.map { String(cString: $0) }
        let services = UnsafeBufferPointer(start: raw.service_uuids, count: raw.service_uuids_len)
            .compactMap { $0.map { String(cString: $0) } }
        let serial = raw.serial_number.map { String(cString: $0) }
        switch transport {
        case .ble:
            detail = .ble(.init(rssi: raw.rssi, connectable: raw.connectable != 0,
                                manufacturerCompanyId: raw.manufacturer_company_id,
                                manufacturerData: raw.manufacturer_data.map { Data(bytes: $0, count: raw.manufacturer_data_len) } ?? Data(),
                                serviceUuids: services))
        case .classic:
            detail = .classic(.init(rssi: raw.rssi, paired: raw.paired != 0, services: services))
        case .usb:
            detail = .usb(.init(vid: raw.vid, pid: raw.pid, interfaceNumber: UInt8(exactly: raw.interface_number),
                                serialNumber: serial))
        case .serial:
            detail = .serial(.init(path: raw.path.map { String(cString: $0) } ?? id,
                                   vid: raw.vid, pid: raw.pid, serialNumber: serial))
        case .all, .net: return nil
        }
    }

    init(_ net: NetDetail) {
        id = "\(net.protocol == .tcp ? "tcp" : "udp")://\(net.host):\(net.port)"
        name = net.serviceInstanceName.flatMap { $0.isEmpty ? nil : $0 } ?? net.hostname
        transport = .net
        detail = .net(net)
    }

    public func toEndpoint() -> ALLBlueEndpoint {
        switch detail {
        case .net(let net): net.protocol == .tcp ? .tcp(TcpEndpoint(host: net.host, port: net.port, bind: net.binding))
            : .udp(UdpEndpoint(remoteHost: net.host, remotePort: net.port, bind: net.binding))
        case .ble: .ble(deviceId: id)
        case .classic: .classic(deviceId: id)
        case .usb(let usb): .usb(vid: usb.vid, pid: usb.pid, serialNumber: usb.serialNumber,
                                 interfaceNumber: usb.interfaceNumber, deviceId: id)
        case .serial(let serial): .serial(path: serial.path)
        }
    }
}
