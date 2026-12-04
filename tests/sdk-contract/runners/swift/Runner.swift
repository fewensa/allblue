import Foundation
import FixtureABI
@testable import ALLBlue
@testable import ALLBlueHid

struct Failure: Error, CustomStringConvertible {
    let description: String
    init(_ reason: String) { description = reason }
}
func equal<T: Equatable>(_ got: T, _ expected: T) throws {
    if got != expected { throw Failure("Expected \(expected), got \(got)") }
}
func bytes(_ hex: String) throws -> Data {
    if hex == "-" { return Data() }
    var result = Data(), start = hex.startIndex
    while start < hex.endIndex {
        guard let end = hex.index(start, offsetBy: 2, limitedBy: hex.endIndex),
              let b = UInt8(hex[start..<end], radix: 16) else { throw Failure("Invalid hex \(hex)") }
        result.append(b)
        start = end
    }
    return result
}

func status<T>(_ expected: Int, _ variant: String? = nil, _ action: () async throws -> T) async throws {
    do { _ = try await action() }
    catch let error as ALLBlueError {
        try equal(Int(error.code.rawValue), expected)
        try equal(error.message.isEmpty, false)
        if let variant {
            let code: [String: ALLBlueError.Code] = ["InvalidArg": .invalidArgument, "NotFound": .notFound,
                "Permission": .permission, "Timeout": .timeout, "Disconnected": .disconnected,
                "PacketTooBig": .packetTooBig, "Unsupported": .unsupported, "Busy": .busy,
                "Io": .io, "Internal": .internalError, "Cancelled": .cancelled]
            try equal(code[variant], error.code)
        }
        return
    } catch let error as ALLBlueHidError {
        try equal(Int(error.code.rawValue), expected)
        try equal(error.message.isEmpty, false)
        return
    }
    try equal(0, expected)
}

final class DataWatch {
    let pump: Task<Void, Never>
    var iterator: AsyncThrowingStream<Data, Error>.Iterator
    init(_ source: AsyncThrowingStream<Data, Error>) {
        let (stream, sink) = AsyncThrowingStream<Data, Error>.makeStream()
        iterator = stream.makeAsyncIterator()
        pump = Task {
            do {
                for try await data in source { sink.yield(data) }
                sink.finish()
            } catch { sink.finish(throwing: error) }
        }
    }
    func stop() async { pump.cancel(); await pump.value }
}

final class Fixture {
    var peer: OpaquePointer?
    var ch: ALLBlueChannel!
    var hid: ALLBlueHidDevice!
    var watches: [String: DataWatch] = [:]
    var states: AsyncStream<ConnectionState>.Iterator?
    var reports: AsyncThrowingStream<HidInputReport, Error>.Iterator?
    var port: UInt16 = 0
    var packets: AsyncStream<ALLBluePacket>.Iterator?
    var devices: AsyncThrowingStream<ALLBlueDevice, Error>.Iterator?
    var closer: Task<Void, Error>?
    var elapsed: UInt64 = 0

    func control(_ op: String, _ a: [String]) throws {
        let withBytes = ["PEER_PUSH_RX", "PEER_PUSH_FLOW", "PEER_SCHEDULE_RX", "PEER_SCHEDULE_FLOW",
                         "PEER_FLOW_AFTER_TX", "ASSERT_PACKET", "ASSERT_OUTPUT", "PEER_INPUT"].contains(op)
        let data = withBytes ? try bytes(a.last!) : Data()
        let arg = withBytes && a.count == 1 ? 0 : Int32(a.first ?? "0")!
        let second = op == "PEER_TX_RULE" ? Int32(a[1])! : 0
        try data.withUnsafeBytes { b in
            try equal(fixture_control(peer, op, arg, second, b.bindMemory(to: UInt8.self).baseAddress, b.count), 0)
        }
    }

    func execute(_ op: String, _ a: [String]) async throws {
        func n(_ i: Int) -> Int { Int(a[i])! }
        func sec(_ i: Int) -> Double { Double(n(i)) / 1000 }
        let start = DispatchTime.now().uptimeNanoseconds
        switch op {
        case "OPEN_CHANNEL", "OPEN_CHANNEL_WITHOUT_FF03":
            guard let raw = fixture_open(&peer, Int32(n(0)), Int32(n(1)), Int32(n(2)), op.hasSuffix("FF03") ? 1 : 0)
                else { throw Failure("Failed opening channel") }
            ch = ALLBlueChannel(OpaquePointer(raw))
        case "OPEN_RADIO": break
        case "ASSERT_WIFI_AP":
            let points = try await WifiHotspot.scanAccessPoints(timeout: 3)
            let i = n(0)
            let ap = points[i]
            try equal(ap.ssid, "Office-" + a[0]); try equal(ap.security.rawValue, Int32(n(2)))
            try equal(ap.bssid, "02:00:00:00:00:0" + a[0]); try equal(ap.frequencyMhz, UInt32(n(1)))
            try equal(ap.band.rawValue, [1, 2, 3, 2][i]); try equal(ap.rssiDbm, i == 3 ? -60 : nil); try equal(ap.seenTimestampMs, nil)
        case "ASSERT_WIFI_CURRENT":
            guard let info = try await WifiHotspot.currentNetwork() else { throw Failure("Missing Wi-Fi info") }
            try equal(info.ssid, "Office-2"); try equal(info.bssid, "02:00:00:00:00:02")
            try equal(info.frequencyMhz, 5955); try equal(info.band, .band6Ghz)
            try equal(info.rssiDbm, nil); try equal(info.seenTimestampMs, nil)
        case "ASSERT_WIFI_CANCEL":
            let token = WifiConnectCancellation()
            let pending = Task { try await WifiHotspot.connect(.init(ssid: .exact("Office-0"), timeout: 5), cancellation: token) }
            let marker = ProcessInfo.processInfo.environment["CONTRACT_WIFI_PENDING"]!
            let deadline = Date().addingTimeInterval(3)
            while !FileManager.default.fileExists(atPath: marker) {
                guard Date() < deadline else { throw Failure("Wi-Fi join never started") }
                try await Task.sleep(nanoseconds: 5_000_000)
            }
            token.cancelConnect()
            do {
                _ = try await pending.value
                throw Failure("Cancelled association succeeded")
            } catch let error as ALLBlueError {
                try equal([n(0), -11].contains(Int(error.code.rawValue)), true)
            }
        case "OPEN_TCP":
            ch = try await ALLBlue.open(TcpEndpoint(host: "127.0.0.1", port: UInt16(n(0)),
                                                    bind: NetworkBinding(localIp: "127.0.0.1")))
        case "OPEN_ACCESS_TCP":
            let endpoint = TcpEndpoint(host: "127.0.0.1", port: UInt16(n(0)), bind: NetworkBinding(localIp: "127.0.0.1"))
            let request = AccessRequest.open(.tcp(endpoint))
            let passive = try await ALLBlue.accessStatus(request)
            let prepared = try await ALLBlue.requestAccess(request, timeout: 3)
            for outcome in [passive, prepared] {
                try equal(outcome.status, .ready)
                guard case .tcp(let target) = outcome.endpoint else { throw Failure("Expected prepared TCP endpoint") }
                try equal(target.host, endpoint.host)
                try equal(target.port, endpoint.port)
                try equal(target.bind?.localIp, endpoint.bind?.localIp)
            }
            guard let target = prepared.endpoint else { throw Failure("Missing prepared target") }
            ch = try await ALLBlue.open(target, interactive: false)
        case "ASSERT_ACCESS_UNSUPPORTED":
            let outcome = try await ALLBlue.requestAccess(.select(.tcp(TcpEndpoint(host: "127.0.0.1", port: 9))))
            try equal(outcome.status, .unsupported)
            try equal(outcome.endpoint == nil, true)
        case "OPEN_UDP":
            port = UInt16(n(0))
            ch = try await ALLBlue.open(UdpEndpoint(remoteHost: "127.0.0.1", remotePort: port))
            packets = ch.watchPackets().makeAsyncIterator()
        case "OPEN_PROBE", "OPEN_MDNS":
            port = UInt16(n(0))
            let host = "127.0.0.1"
            var options = NetDiscoveryOptions()
            options.bind = NetworkBinding(localIp: host)
            if op == "OPEN_PROBE" {
                options.udpProbes = [UInt8(7), 8].map {
                    UdpProbeSpec(port: port, payload: Data([$0]), target: .unicast(host), interval: 5,
                                 responsePort: UInt16(n(1)))
                }
            } else {
                options.mdnsServiceTypes = ["_pdl-datastream._tcp"]
                options.mdnsDestination = host + ":" + String(port)
            }
            devices = ALLBlue.discover(options).makeAsyncIterator()
        case "ASSERT_DATAGRAM":
            guard let packet = await packets?.next() else { throw Failure("Missing UDP packet") }
            try equal(packet.data, bytes(a[0]))
            try equal(packet.remoteIp, "127.0.0.1"); try equal(packet.remotePort, port)
        case "ASSERT_PROBE_RESPONSE", "ASSERT_DNS_SD":
            guard let device = try await devices?.next(), case .net(let detail) = device.detail
                else { throw Failure("Missing discovered network device") }
            try equal(detail.host, "127.0.0.1"); try equal(detail.port, port)
            if op == "ASSERT_PROBE_RESPONSE" {
                try equal(detail.rawProbeResponse, bytes(a[0]))
            } else {
                let name = String(decoding: try bytes(a[0]), as: UTF8.self)
                try equal(device.name, name); try equal(detail.serviceInstanceName, name)
                try equal(detail.hostname, a[1]); try equal(detail.serviceType, a[2])
                let txt = Dictionary(uniqueKeysWithValues: detail.txtRecords.map { ($0.key, $0.value) })
                try equal(txt["id"], Data("176".utf8)); try equal(txt["mode"], Data("raw".utf8))
            }
        case "DELAY_READ": try await Task.sleep(nanoseconds: UInt64(n(0)) * 1_000_000)
        case "OPEN_HID":
            guard let raw = fixture_hid(&peer, Int32(n(0))) else { throw Failure("Failed opening HID") }
            hid = ALLBlueHidDevice(OpaquePointer(raw))
        case "WATCH_OPEN": watches[a[0]] = DataWatch(ch.watch())
        case "WATCH_CLOSE":
            guard let watch = watches.removeValue(forKey: a[0]) else { throw Failure("Missing watcher") }
            await watch.stop()
        case "WATCH_STATE_OPEN": states = ch.watchState().makeAsyncIterator()
        case "ASSERT_DISCONNECTED_EVENT":
            while let state = await states!.next() {
                if state == .disconnected { return }
            }
            throw Failure("State stream ended before disconnect")
        case "ASSERT_WATCH_NEXT": try equal(try await watches[a[0]]!.iterator.next(), try bytes(a[1]))
        case "CLEAR_READ_BUFFER": try ch.clearReadBuffer()
        case "ASSERT_READ": try equal(try await ch.read(maxBytes: n(0), timeout: sec(1)), try bytes(a[2]))
        case "ASSERT_READ_EXACT": try equal(try await ch.readExact(length: n(0), timeout: sec(1)), try bytes(a[2]))
        case "ASSERT_READ_STATUS": try await status(n(2)) { try await ch.read(maxBytes: n(0), timeout: sec(1)) }
        case "ASSERT_EXACT_STATUS": try await status(n(2)) { try await ch.readExact(length: n(0), timeout: sec(1)) }
        case "ASSERT_TRY_READ": try equal(try ch.tryRead(maxBytes: n(0)), try bytes(a[1]))
        case "ASSERT_WRITE", "ASSERT_WRITE_ERROR":
            try await status(Int(a.last!)!, op.hasSuffix("ERROR") ? a[1] : nil) { try await ch.write(bytes(a[0])) }
        case "SET_CUSTOM_FLOW":
            try ch.setCustomFlow(CustomFlowConfig(initialCredits: UInt32(n(0)), initialMtu: UInt32(n(1))) { data in
                FlowDecision(creditDelta: Int32(data.first ?? 0),
                             newMtu: data.count < 3 ? 0 : Int32(data[1]) | Int32(data[2]) << 8)
            })
        case "UNSET_CUSTOM_FLOW": try ch.setCustomFlow(nil)
        case "SCHEDULE_CLOSE":
            let channel = ch!, delay = UInt64(n(0)) * 1_000_000
            closer = Task { try await Task.sleep(nanoseconds: delay); channel.close() }
        case "ASSERT_CLOSE": ch.close()
        case "ASSERT_CANCEL_PENDING":
            let channel = ch!
            let task = Task { try await channel.readExact(length: 1, timeout: 2) }
            try await Task.sleep(nanoseconds: UInt64(n(0)) * 1_000_000)
            let cancel = DispatchTime.now().uptimeNanoseconds
            task.cancel()
            do { _ = try await task.value; throw Failure("Cancelled read succeeded") }
            catch is CancellationError {}
            catch let error as ALLBlueError where error.code.rawValue == -11 {}
            try equal(DispatchTime.now().uptimeNanoseconds - cancel < 250_000_000, true)
        case "ASSERT_NET_TRANSPORT": try equal(Transport.net.rawValue, Int32(n(0)))
        case "ASSERT_ELAPSED":
            if elapsed < UInt64(n(0)) || elapsed >= UInt64(n(1)) { throw Failure("Elapsed \(elapsed)ms") }
        case "HID_OUTPUT": try await hid.writeOutputReport(reportId: UInt8(n(0)), data: bytes(a[1]))
        case "HID_SEND_FEATURE": try await hid.sendFeatureReport(reportId: UInt8(n(0)), data: bytes(a[1]))
        case "ASSERT_FEATURE": try equal(try await hid.getFeatureReport(reportId: UInt8(n(0))), try bytes(a[1]))
        case "ASSERT_FEATURE_STATUS": try await status(n(1)) { try await hid.getFeatureReport(reportId: UInt8(n(0))) }
        case "ASSERT_INPUT":
            let report = try await hid.readInputReport(maxBytes: n(0))
            try equal(report.reportId, UInt8(n(1))); try equal(report.data, try bytes(a[2]))
        case "ASSERT_INPUT_STATUS": try await status(n(2)) { try await hid.readInputReport(maxBytes: n(0), timeout: sec(1)) }
        case "HID_WATCH": reports = hid.watchInputReports().makeAsyncIterator()
        case "ASSERT_HID_WATCH":
            guard let report = try await reports!.next() else { throw Failure("HID stream ended") }
            try equal(report.reportId, UInt8(n(0))); try equal(report.data, try bytes(a[1]))
        case "HID_CLEAR": try hid.clearReadBuffer()
        case "HID_CLOSE": hid.close()
        default: try control(op, a)
        }
        elapsed = (DispatchTime.now().uptimeNanoseconds - start) / 1_000_000
    }

    func finish() async throws {
        try await closer?.value
        contract_join(peer)
        for watch in watches.values { await watch.stop() }
        ch?.close(); hid?.close()
        contract_free(peer)
    }
}

@main struct Runner {
    static func main() async throws {
        let args = ProcessInfo.processInfo.arguments
        let text = try String(contentsOfFile: args[2], encoding: .utf8)
        var fixture: Fixture?, name = "", count = 0
        for line in text.split(separator: "\n") {
            let fields = line.split(separator: " ").map(String.init), op = fields[0]
            switch op {
            case "CASE":
                guard fixture == nil else { throw Failure("Nested case") }
                fixture = Fixture(); name = fields[1]; count = 0
            case "END_CASE":
                try await fixture!.finish(); fixture = nil
                print("CONTRACT_PASS \(args[1]) \(name) \(count)")
            default:
                do { try await fixture!.execute(op, Array(fields.dropFirst())) }
                catch { throw Failure("\(name): \(line): \(error)") }
                if op.hasPrefix("ASSERT_") { count += 1 }
            }
        }
        guard fixture == nil else { throw Failure("Unterminated case") }
    }
}
