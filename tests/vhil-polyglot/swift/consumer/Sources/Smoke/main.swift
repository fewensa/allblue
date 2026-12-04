import ALLBlue
import ALLBlueHid
import Foundation

func bus(_ kind: String) async throws {
    let env = ProcessInfo.processInfo.environment
    if kind == "hid" {
        let records = try await ALLBlueHidDevice.devices {
            $0.vid == UInt16(env["VHIL_HID_VID"]!) && $0.pid == UInt16(env["VHIL_HID_PID"]!)
        }
        precondition(records.count == 1)
        let device = try await ALLBlueHidDevice.open(records[0])
        defer { device.close() }
        let data = Data(repeating: 0x53, count: 64)
        try await device.writeOutputReport(reportId: 0, data: data)
        let reply = try await device.readInputReport(maxBytes: 64, timeout: 5)
        precondition(reply.reportId == 0 && reply.data == data)
        return
    }
    let endpoint: ALLBlueEndpoint
    switch kind {
    case "ble": endpoint = .ble(deviceId: env["VHIL_BLE_ADDR"]!)
    case "spp": endpoint = .classic(deviceId: env["VHIL_SPP_ADDR"]!, secure: false,
                                    rfcommChannel: env["VHIL_RFCOMM_CHANNEL"].flatMap(UInt8.init))
    case "usb": endpoint = .usb(vid: UInt16(env["VHIL_USB_VID"]!)!, pid: UInt16(env["VHIL_USB_PID"]!)!)
    default: fatalError("unknown transport")
    }
    let ch = try await ALLBlue.open(endpoint)
    defer { ch.close() }
    let frame = Data([0, 83, 255])
    try await ch.write(frame, mode: kind == "ble" ? .ivtFf03 : .default)
    let reply = try await ch.readExact(length: 3, timeout: 5)
    precondition(reply == frame)
}

func exercise() async throws {
    let kind = ProcessInfo.processInfo.environment["VHIL_CASE"]!
    if kind != "serial" { try await bus(kind); return }
    let reject: @Sendable (ALLBlueDevice) -> Bool = { device in
        guard case .serial = device.toEndpoint() else { fatalError("serial endpoint") }
        return false
    }
    let devices = try await ALLBlue.devices(transport: .serial, filter: reject)
    precondition(devices.isEmpty)
    let scan = Task {
        for try await _ in ALLBlue.discover(transport: .serial, filter: reject) {
            fatalError("filtered discovery event")
        }
    }
    defer { scan.cancel() }
    let reports = try await ALLBlueHidDevice.devices { _ in false }
    precondition(reports.isEmpty)
    let path = ProcessInfo.processInfo.environment["VHIL_PTY_PATH"]!
    let ch = try await ALLBlue.open(.serial(path: path))
    defer { ch.close() }
    precondition(ch.state == .connected && ch.maxPacketSize > 0)
    let states = ch.watchState()
    var watch = ch.watch().makeAsyncIterator()
    let marker = Data([0xa5])
    try await ch.write(marker)
    let seen = try await watch.next()
    precondition(seen == marker)
    try ch.clearReadBuffer()
    let empty = try ch.tryRead()
    precondition(empty.isEmpty)
    precondition(WriteMode.customFlow.rawValue == 1000)
    try ch.setCustomFlow(CustomFlowConfig(initialCredits: 256, initialMtu: 64) { _ in FlowDecision() })
    let payload = Data(UInt8.min...UInt8.max)
    try await ch.write(payload, mode: .customFlow)
    let first = try await ch.read(maxBytes: 1, timeout: 5)
    let tail = try await ch.readExact(length: 255, timeout: 5)
    precondition(first + tail == payload)
    var copy = Data()
    while copy.count < payload.count {
        guard let packet = try await watch.next() else { fatalError("watch ended") }
        copy.append(packet)
    }
    precondition(copy == payload)
    withExtendedLifetime(states) {}
}

try await exercise()
