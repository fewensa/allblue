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
                "Io": .io, "Internal": .internalError]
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
